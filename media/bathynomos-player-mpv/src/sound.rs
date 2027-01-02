//! The sound: libmpv decodes the songs, and goes from one to the next without a gap.

use std::collections::HashMap;
use std::fs::File;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bathynomos_player::playback::{Mark, Order, Report, Ticket};
use bathynomos_player::times::is_likely;
use libmpv2::{Mpv, mpv_error};
use tracing::{error, warn};

use crate::events::{self, Entry, Event};
use crate::files::Files;

/// How often the place in a song is told, in seconds of the song.
const TOLD_EVERY: f64 = 0.2;
/// A song that stops this long before its end was cut, in seconds: its drive or its
/// server is gone. The end of what is heard is not told to the instant.
const CUT: f64 = 5.0;

/// More chapters than any book has, and more letters than the title of one: a file made to
/// have more loses them.
const MOST_MARKS: i64 = 500;
const LONGEST_TITLE: usize = 50;

/// The tickets of the songs given to libmpv.
type Tickets = Arc<Mutex<HashMap<Entry, Ticket>>>;

pub struct Sound {
    mpv: Arc<Mpv>,
    tickets: Tickets,
    files: &'static Files,
    /// The address of the song that comes next, which may not be open yet.
    following: Option<String>,
    follower: Option<JoinHandle<()>>,
}

impl Sound {
    /// Calls `report` with all that happens to the songs, from another thread.
    pub fn new(report: impl Fn(Report) + Send + 'static) -> anyhow::Result<Self> {
        let mpv = Mpv::with_initializer(|mpv| {
            // The covers in the files are not films.
            mpv.set_option("vid", "no")?;
            mpv.set_option("vo", "null")?;
            mpv.set_option("gapless-audio", "weak")?;
            mpv.set_option("prefetch-playlist", true)?;
            // Songs of several albums are as loud as each other.
            mpv.set_option("replaygain", "album")?;
            // Without a sound output, what plays still goes on.
            mpv.set_option("audio-fallback-to-null", true)?;
            // What is read ahead of a song, in bytes.
            mpv.set_option("demuxer-max-bytes", 16 << 20)?;
            mpv.set_option("demuxer-max-back-bytes", 4 << 20)?;
            // A libmpv built without scripts has neither.
            for scripts in ["load-scripts", "ytdl"] {
                match mpv.set_option(scripts, false) {
                    Err(libmpv2::Error::Raw(mpv_error::OptionNotFound)) => {}
                    set => set?,
                }
            }
            Ok(())
        })?;
        mpv.disable_deprecated_events()?;
        events::observe(&mpv)?;
        let files = Files::of(&mpv)?;
        let mpv = Arc::new(mpv);
        let tickets = Tickets::default();
        let follower = {
            let (mpv, tickets) = (Arc::clone(&mpv), Arc::clone(&tickets));
            thread::Builder::new()
                .name("music".into())
                .spawn(move || follow(&mpv, &tickets, report))?
        };
        Ok(Self {
            mpv,
            tickets,
            files,
            following: None,
            follower: Some(follower),
        })
    }

    /// Does what the playback asks.
    pub fn obey(&mut self, order: Order<File>) -> anyhow::Result<()> {
        match order {
            Order::Open(file, ticket, start) => {
                let mut tickets = lock(&self.tickets);
                self.files.clear();
                let start = format!("start={start}");
                self.load(file, "replace", &start)?;
                self.following = None;
                tickets.clear();
                tickets.insert(self.last_entry()?, ticket);
            }
            Order::FollowWith(next) => {
                // Takes out all but the song that plays.
                self.mpv.command("playlist-clear", &[])?;
                // That one may have been the next, and not be open yet.
                let plays = self.mpv.get_property::<String>("playlist/0/filename");
                let plays = plays.unwrap_or_default();
                if let Some(address) = self.following.take().filter(|it| *it != plays) {
                    self.files.forget(&address);
                }
                if let Some((file, ticket)) = next {
                    let mut tickets = lock(&self.tickets);
                    self.following = Some(self.load(file, "append", "")?);
                    tickets.insert(self.last_entry()?, ticket);
                }
            }
            Order::Play => self.mpv.set_property("pause", false)?,
            Order::Pause => self.mpv.set_property("pause", true)?,
            Order::Seek(position) => self.seek(position)?,
            Order::Speed(speed) => self.mpv.set_property("speed", speed)?,
            Order::Loudness(part) => self.mpv.set_property("volume", 100.0 * part)?,
            Order::Stop => self.mpv.command("stop", &[])?,
        }
        Ok(())
    }

    /// Gives the address of the file.
    fn load(&self, file: File, how: &str, options: &str) -> anyhow::Result<String> {
        let (address, is_fetched) = self.files.put(file)?;
        let cache = if is_fetched {
            "cache=yes"
        } else {
            "cache=auto"
        };
        let options = format!("{cache},{options}");
        events::load(&self.mpv, &address, how, &options)?;
        Ok(address)
    }

    /// Goes to a place in the song, in seconds, unless it has just ended.
    fn seek(&self, position: f64) -> Result<(), libmpv2::Error> {
        let position = position.to_string();
        match self.mpv.command("seek", &[&position, "absolute+exact"]) {
            Err(libmpv2::Error::Raw(mpv_error::Command)) => Ok(()),
            sought => sought,
        }
    }

    /// What libmpv calls the song it was given last: nothing else adds any.
    fn last_entry(&self) -> Result<Entry, libmpv2::Error> {
        let count: i64 = self.mpv.get_property("playlist-count")?;
        self.mpv.get_property(&format!("playlist/{}/id", count - 1))
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        // Ends the thread that follows the songs.
        if let Err(error) = self.mpv.command("quit", &[]) {
            warn!(%error, "the music did not close");
            return;
        }
        let follower = self.follower.take();
        if follower.is_some_and(|thread| thread.join().is_err()) {
            warn!("the thread that follows the music failed");
        }
    }
}

fn lock(tickets: &Tickets) -> MutexGuard<'_, HashMap<Entry, Ticket>> {
    tickets.lock().unwrap_or_else(PoisonError::into_inner)
}

fn follow(mpv: &Mpv, tickets: &Tickets, report: impl Fn(Report)) {
    // Waits for the ticket of a song that has just been given.
    let ticket = |entry| lock(tickets).get(&entry).copied();
    let mut current = None;
    // Of the current song, in seconds.
    let (mut position, mut length) = (0.0, 0.0);
    let mut told_at: Option<f64> = None;
    loop {
        let told = match events::next(mpv) {
            Event::Closed => break,
            Event::Started(entry) => {
                current = ticket(entry);
                (position, length, told_at) = (0.0, 0.0, None);
                current.map(Report::Started)
            }
            Event::Opened => {
                let marks = marks(mpv);
                current
                    .filter(|_| !marks.is_empty())
                    .map(|it| Report::Marked(it, marks))
            }
            Event::Failed(entry, error) => {
                error!(%error, "a song does not play");
                ticket(entry).map(Report::Failed)
            }
            Event::Finished(entry) if position + CUT < length => {
                error!("a song was cut before its end");
                ticket(entry).map(Report::Failed)
            }
            Event::Finished(_) => None,
            Event::Measured(told) => {
                length = if is_likely(told) { told } else { 0.0 };
                None
            }
            Event::Reached(told) if is_likely(told.max(0.0)) => {
                // libmpv starts some songs a little before their beginning.
                position = told.max(0.0);
                let is_near = |it: f64| (position - it).abs() < TOLD_EVERY;
                if told_at.is_some_and(is_near) {
                    continue;
                }
                told_at = Some(position);
                current.map(|it| Report::Reached(it, position))
            }
            Event::Idle => current.take().map(Report::Ended),
            Event::Reached(_) | Event::Other => None,
        };
        if let Some(told) = told {
            report(told);
        }
    }
}

/// The chapters of the song that plays, in order.
fn marks(mpv: &Mpv) -> Vec<Mark> {
    let count = mpv.get_property("chapter-list/count").unwrap_or(0);
    let marks = (0..MOST_MARKS.min(count)).filter_map(|index| {
        let start = mpv.get_property::<f64>(&format!("chapter-list/{index}/time"));
        let title = mpv.get_property::<String>(&format!("chapter-list/{index}/title"));
        let title = title.map(|it| it.trim().chars().take(LONGEST_TITLE).collect::<String>());
        Some(Mark {
            // The first one of an MP3 is before its sound, which starts a little late.
            start: Duration::try_from_secs_f64(
                start.ok().filter(|it| is_likely(it.max(0.0)))?.max(0.0),
            )
            .ok()?,
            title: title.ok().filter(|it| !it.is_empty()),
        })
    });
    let mut marks: Vec<_> = marks.collect();
    marks.sort_by_key(|mark| mark.start);
    marks
}
