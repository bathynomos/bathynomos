//! The film: libmpv decodes it, plays its sound, and draws it on the [`Screen`].

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use anyhow::Context as _;
use bathynomos_player::film::{Height, Opened, Order, Report, Told, Track};
use bathynomos_player::times::is_likely;
use bathynomos_player::wire::Wire;
use libmpv2::events::{Event, PropertyData};
use libmpv2::{EndFileReason, Format, Mpv, mpv_end_file_reason, mpv_error};
use serde::Deserialize;
use tracing::{debug, error, warn};

use crate::files::Files;
use crate::screen::Screen;
use crate::voices;

/// How much of a film is kept in memory, in bytes.
const AHEAD: i64 = 64 << 20;
const BEHIND: i64 = 32 << 20;
/// More scenes and more tracks than any film has, and more letters than the title of one.
const MOST_SCENES: i64 = 500;
const MOST_TRACKS: usize = 200;
const LONGEST_TITLE: usize = 200;

const POSITION: &str = "time-pos";
const LENGTH: &str = "duration";
/// Whether the film stands still until more of it is read.
const STARVED: &str = "paused-for-cache";
/// The channels of the sound, as it is decoded.
const LAYOUT: &str = "audio-params/channels";
/// The option for the subtitles in files of their own.
const FILES: &str = "sub-files";
/// The formats of the subtitles that are pictures, by their names in FFmpeg.
const DRAWN_SUBTITLES: [&str; 5] = [
    "dvb_subtitle",
    "dvb_teletext",
    "dvd_subtitle",
    "hdmv_pgs_subtitle",
    "xsub",
];
/// The type of the tracks that are subtitles.
const SUBTITLES: &str = "sub";

/// The files of subtitles of the film: what the application calls them, and their addresses.
type Subtitles = Vec<(usize, String)>;

pub struct Film {
    mpv: Arc<Mpv>,
    files: &'static Files,
    subtitles: Arc<Mutex<Subtitles>>,
    /// Whether the voices are raised over the rest of the sound.
    has_clear_voices: Arc<AtomicBool>,
    /// `None` once it is closed.
    screen: Option<Screen>,
    follower: Option<JoinHandle<()>>,
}

impl Film {
    /// Tells `wire` what happens to the film, from other threads. The chip of this render node
    /// draws it, if it can.
    pub fn new(wire: &Arc<Wire>, chip: Option<String>) -> anyhow::Result<Self> {
        let mpv = Mpv::with_initializer(|options| {
            // One pass for each picture suits the chip of a console. The several that libmpv
            // makes otherwise also leave a paused film black at times, with the finer filters
            // and the drivers that draw with the processor.
            options.set_option("profile", "fast")?;
            options.set_option("vo", "libmpv")?;
            options.set_option("hwdec", "auto-safe")?;
            // Without a sound output, the film still goes on.
            options.set_option("audio-fallback-to-null", true)?;
            // Nothing says what these files may refer to.
            options.set_option("access-references", false)?;
            options.set_option("demuxer-max-bytes", AHEAD)?;
            options.set_option("demuxer-max-back-bytes", BEHIND)?;
            // A libmpv built without scripts has neither.
            for scripts in ["load-scripts", "ytdl"] {
                match options.set_option(scripts, false) {
                    Err(libmpv2::Error::Raw(mpv_error::OptionNotFound)) => {}
                    set => set?,
                }
            }
            options.set_option("osd-level", 0_i64)?;
            options.set_option("sid", "no")?;
            // For a picture of 720 lines, whatever its size.
            options.set_option("sub-font-size", 38_i64)?;
            options.set_option("sub-margin-y", 40_i64)?;
            options.set_option("sub-border-size", 2.0)
        })?;
        mpv.disable_deprecated_events()?;
        for property in [POSITION, LENGTH] {
            mpv.observe_property(property, Format::Double, 0)?;
        }
        mpv.observe_property(LAYOUT, Format::String, 0)?;
        mpv.observe_property(STARVED, Format::Flag, 0)?;
        let files = Files::of(&mpv)?;
        let mpv = Arc::new(mpv);
        let screen = Screen::new(Arc::clone(&mpv), Arc::clone(wire), chip)?;
        let has_clear_voices = Arc::<AtomicBool>::default();
        let subtitles = Arc::<Mutex<Subtitles>>::default();
        let follower = {
            let (mpv, wire) = (Arc::clone(&mpv), Arc::clone(wire));
            let (clear, subtitles) = (Arc::clone(&has_clear_voices), Arc::clone(&subtitles));
            thread::Builder::new().name("film".into()).spawn(move || {
                follow(&mpv, &clear, &subtitles, |report| {
                    if let Err(error) = wire.send(&Told::Report(report), &[] as &[File]) {
                        debug!(%error, "nobody waits for what plays");
                    }
                });
            })?
        };
        Ok(Self {
            mpv,
            files,
            subtitles,
            has_clear_voices,
            screen: Some(screen),
            follower: Some(follower),
        })
    }

    /// Does what the application asks, with the files that came with it.
    pub fn obey(&self, order: &Order, files: Vec<File>) -> anyhow::Result<()> {
        match *order {
            Order::Open {
                position,
                ref subtitles,
            } => self.open(files, subtitles, position)?,
            Order::Play => self.mpv.set_property("pause", false)?,
            Order::Pause => self.mpv.set_property("pause", true)?,
            Order::Seek(position) => self
                .mpv
                .command("seek", &[&position.to_string(), "absolute+exact"])?,
            Order::Speak { voice, clear } => {
                self.mpv.set_property("aid", voice)?;
                self.has_clear_voices.store(clear, Ordering::Relaxed);
                filter_sound(&self.mpv, clear)?;
            }
            Order::Subtitles { shown, second } => {
                // libmpv refuses a track that is still the other one.
                self.mpv.set_property("secondary-sid", "no")?;
                self.show("sid", shown)?;
                self.show("secondary-sid", second)?;
            }
            Order::PutSubtitles(height) => self.put_subtitles(height)?,
            Order::Fit(width, height) => {
                if let Some(screen) = &self.screen {
                    screen.fit(width, height);
                }
            }
            Order::Free { surfaces, place } => {
                if let Some(screen) = &self.screen {
                    screen.free(surfaces, place);
                }
            }
        }
        Ok(())
    }

    fn open(&self, files: Vec<File>, subtitles: &[usize], position: f64) -> anyhow::Result<()> {
        let mut addresses = files.into_iter().map(|file| self.files.put(file));
        let (film, is_fetched) = addresses
            .next()
            .context("an order came without its film")??;
        let subtitles = subtitles.iter().zip(addresses);
        let subtitles = subtitles.map(|(file, put)| Ok((*file, put?.0)));
        let subtitles = subtitles.collect::<io::Result<Subtitles>>()?;
        let cache = if is_fetched { "yes" } else { "auto" };
        self.mpv.set_property("cache", cache)?;
        self.mpv.set_property("start", position.to_string())?;
        self.mpv.set_property("pause", true)?;
        for (_, file) in &subtitles {
            self.mpv.command("change-list", &[FILES, "append", file])?;
        }
        *self
            .subtitles
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = subtitles;
        Ok(self.mpv.command("loadfile", &[&film])?)
    }

    fn show(&self, place: &str, track: Option<i64>) -> Result<(), libmpv2::Error> {
        match track {
            Some(track) => self.mpv.set_property(place, track),
            None => self.mpv.set_property(place, "no"),
        }
    }

    fn put_subtitles(&self, height: Height) -> Result<(), libmpv2::Error> {
        // The lowest line, in hundredths of the height of the picture.
        let position = match height {
            Height::Bottom | Height::Hidden => 100_i64,
            Height::Middle => 53,
            Height::Top => 15,
        };
        self.mpv.set_property("sub-pos", position)?;
        self.mpv
            .set_property("sub-visibility", height != Height::Hidden)?;
        // The second ones stay at the top, unless the others go there.
        let has_top = matches!(height, Height::Bottom | Height::Middle);
        self.mpv.set_property("secondary-sub-visibility", has_top)
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        self.screen = None;
        // Ends the thread that follows the film.
        if let Err(error) = self.mpv.command("quit", &[]) {
            warn!(%error, "the film did not close");
            return;
        }
        let follower = self.follower.take();
        if follower.is_some_and(|thread| thread.join().is_err()) {
            warn!("the thread that follows the film failed");
        }
    }
}

/// Gives the sound that plays the filter it needs, or none.
fn filter_sound(mpv: &Mpv, has_clear_voices: bool) -> Result<(), libmpv2::Error> {
    let filter = has_clear_voices
        // Not known until the first of the sound is decoded.
        .then(|| mpv.get_property::<String>(LAYOUT).ok())
        .flatten()
        .map(|layout| format!("lavfi=[{}]", voices::raise(&layout)))
        .unwrap_or_default();
    mpv.set_property("af", filter)
}

fn follow(
    mpv: &Mpv,
    has_clear_voices: &AtomicBool,
    subtitles: &Mutex<Subtitles>,
    report: impl Fn(Report),
) {
    loop {
        match mpv.wait_event(-1.0) {
            Some(Ok(Event::Shutdown)) => break,
            Some(Ok(Event::FileLoaded)) => {
                let files = subtitles.lock().unwrap_or_else(PoisonError::into_inner);
                report(Report::Opened(describe(mpv, &files)));
            }
            Some(Ok(Event::PropertyChange { name, change, .. })) => match (name, change) {
                (POSITION, PropertyData::Double(position)) if is_likely(position.abs()) => {
                    report(Report::Reached(position))
                }
                (LENGTH, PropertyData::Double(length)) if is_likely(length) => {
                    report(Report::Lasts(length))
                }
                (STARVED, PropertyData::Flag(is_starved)) => report(Report::Starved(is_starved)),
                (LAYOUT, _) => {
                    let is_clear = has_clear_voices.load(Ordering::Relaxed);
                    if let Err(error) = filter_sound(mpv, is_clear) {
                        warn!(%error, "the voices are not made clear");
                    }
                }
                _ => {}
            },
            // libmpv tells it even when it found no picture to show; the film
            // has no position then.
            Some(Ok(Event::PlaybackRestart)) if mpv.get_property::<f64>(POSITION).is_ok() => {
                report(Report::Arrived);
            }
            Some(Ok(Event::EndFile(reason))) if is_end(reason) => report(Report::Ended),
            Some(Err(error)) => {
                error!(%error, "the film cannot be played");
                report(Report::Failed);
            }
            _ => {}
        }
    }
}

fn is_end(reason: EndFileReason) -> bool {
    reason == mpv_end_file_reason::Eof
}

/// A track, as libmpv describes it.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Described {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    default: bool,
    #[serde(default)]
    forced: bool,
    #[serde(default)]
    visual_impaired: bool,
    #[serde(default)]
    hearing_impaired: bool,
    #[serde(default)]
    demux_channel_count: u32,
    external_filename: Option<String>,
    /// What the file says of the track, from libmpv 0.40 on.
    #[serde(default)]
    metadata: HashMap<String, String>,
}

impl Described {
    fn track(self, files: &[(usize, String)]) -> Track {
        // Matroska files count what shows; older tools name the language of the
        // count.
        let lines = ["NUMBER_OF_FRAMES", "NUMBER_OF_FRAMES-eng"]
            .iter()
            .find_map(|tag| self.metadata.get(*tag)?.parse().ok());
        let file = self.external_filename;
        Track {
            id: self.id,
            language: short(&self.lang),
            // That of a file would be its address.
            title: match file {
                Some(_) => String::new(),
                None => short(&self.title),
            },
            is_default: self.default,
            is_forced: self.forced,
            is_for_impaired: self.visual_impaired || self.hearing_impaired,
            channels: self.demux_channel_count,
            lines,
            is_drawn: DRAWN_SUBTITLES.contains(&&*self.codec),
            file: file.and_then(|file| {
                let mut files = files.iter();
                files.find(|(_, it)| *it == file).map(|(name, _)| *name)
            }),
        }
    }
}

fn short(text: &str) -> String {
    text.chars().take(LONGEST_TITLE).collect()
}

/// The voices and the subtitles of the film.
fn read_tracks(mpv: &Mpv, files: &[(usize, String)]) -> (Vec<Track>, Vec<Track>) {
    let described: Vec<Described> = mpv
        .get_property::<String>("track-list")
        .map_err(|error| error.to_string())
        .and_then(|list| serde_json::from_str(&list).map_err(|error| error.to_string()))
        .unwrap_or_else(|error| {
            warn!(%error, "the voices and the subtitles of the film are not known");
            Vec::new()
        });
    let (mut voices, mut subtitles) = (Vec::new(), Vec::new());
    for track in described.into_iter().take(MOST_TRACKS) {
        match &*track.kind {
            "audio" => voices.push(track.track(files)),
            SUBTITLES => subtitles.push(track.track(files)),
            _ => {}
        }
    }
    (voices, subtitles)
}

/// What a film does not tell is left out: it plays all the same.
fn describe(mpv: &Mpv, files: &[(usize, String)]) -> Opened {
    let title: Option<String> = mpv.get_property("metadata/by-key/title").ok();
    let (voices, subtitles) = read_tracks(mpv, files);
    let scenes: i64 = mpv.get_property("chapter-list/count").unwrap_or_default();
    Opened {
        title: title.as_deref().map(short),
        seekable: mpv.get_property("seekable").unwrap_or_default(),
        scenes: (0..scenes.min(MOST_SCENES))
            .map(|scene| mpv.get_property(&format!("chapter-list/{scene}/time")))
            .collect::<Result<Vec<f64>, _>>()
            .ok()
            .filter(|scenes| scenes.iter().all(|it| is_likely(it.abs())))
            .unwrap_or_default(),
        voices,
        subtitles,
    }
}
