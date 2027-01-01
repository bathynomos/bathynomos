//! What the views see of what is heard, and what they tell of a finger on it.

use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use bathynomos_audio_core::book::SPEEDS;
use bathynomos_audio_core::listening::Listening;
use bathynomos_audio_core::lyrics::Lyrics;
use bathynomos_audio_core::stage::{Choice, Control, Errand, Face, Sign, Stage};
use bathynomos_audio_core::timer::{self, Until};
use bathynomos_audio_core::track::Track;
use bathynomos_controller::buttons::{Button, Repeat};
use bathynomos_kit::worker::Worker;
use bathynomos_media::title::{Id, Picture, Title};
use bathynomos_media::{Heard, Songs};
use bathynomos_player::playback::Report;
use bathynomos_player::player::Player;
use bathynomos_player::queue::{self, Queue};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QVariant};
use tracing::warn;

use crate::book::{place, shown_direction};
use crate::bridge::{MediaSpace, ffi};
use crate::told::{List, Map, list, map, number, text};

/// Where the music plays.
pub struct Sound {
    stage: Stage,
    songs: Arc<Songs>,
    /// Only its thread waits for it.
    player: Arc<Mutex<Player<Track>>>,
    /// Gives the orders, in order.
    worker: Worker,
    /// Looks for the words, which may take longer.
    reader: Worker,
    /// It is over the pages.
    is_shown: bool,
}

impl MediaSpace {
    /// Has the songs play in the pages, with the program that is there.
    pub fn open_sound(
        mut self: Pin<&mut Self>,
        songs: Arc<Songs>,
        program: &Path,
    ) -> io::Result<()> {
        let there = self.qt_thread();
        let report = move |report| {
            // The window may have closed.
            let _ = there.queue(move |space| space.take_report(report));
        };
        let player = Player::new(program, |track: Track| track.open(), report);
        self.as_mut().rust_mut().stage = Some(Sound {
            stage: Stage::default(),
            songs,
            player: Arc::new(Mutex::new(player)),
            worker: Worker::new("sound")?,
            reader: Worker::new("words")?,
            is_shown: false,
        });
        Ok(())
    }

    /// Plays a title, and shows it. Tells whether it is one that is heard.
    pub(crate) fn listen(mut self: Pin<&mut Self>, title: &Title) -> bool {
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return false;
        };
        let stage = &mut sound.stage;
        let is_read =
            |listening: &Listening| Id::Audiobook(listening.id().to_owned()) == *title.page();
        if stage.listening().is_some_and(is_read) {
            if !stage.is_playing() {
                stage.toggle();
            }
        } else {
            match sound.songs.heard(title) {
                Some(Heard::Album(tracks, first)) => stage.play(Queue::new(tracks, first)),
                Some(Heard::Book(listening, tracks)) => stage.listen(*listening, tracks),
                None => return false,
            }
        }
        sound.is_shown = true;
        self.tell_sound(true);
        true
    }

    pub(crate) fn is_listening(&self) -> bool {
        self.stage.as_ref().is_some_and(|sound| sound.is_shown)
    }

    /// Gives a press to what is heard, or to what leads there. Tells whether it took it.
    pub(crate) fn press_sound(self: Pin<&mut Self>, button: Button) -> bool {
        if self.is_listening() {
            self.with_stage(|stage| stage.press(button));
            return true;
        }
        let is_there = self
            .stage
            .as_ref()
            .is_some_and(|it| it.stage.song().is_some());
        if button == Button::Action && is_there {
            self.show_sound();
            return true;
        }
        false
    }

    pub(crate) fn repeat_sound(self: Pin<&mut Self>, repeat: Repeat) -> bool {
        let is_listening = self.is_listening();
        if is_listening {
            self.with_stage(|stage| stage.repeat(repeat));
        }
        is_listening
    }

    pub(crate) fn release_sound(self: Pin<&mut Self>, button: Button) {
        if self.is_listening() {
            self.with_stage(|stage| stage.release(button));
        }
    }

    /// The music stops for a film.
    pub(crate) fn hush(self: Pin<&mut Self>) {
        self.with_stage(|stage| {
            if stage.is_playing() {
                stage.toggle();
            }
        });
    }

    pub(crate) fn show_sound(mut self: Pin<&mut Self>) {
        if let Some(sound) = &mut self.as_mut().rust_mut().stage {
            sound.is_shown = true;
            self.tell_sound(true);
        }
    }

    pub(crate) fn touch_sound(self: Pin<&mut Self>, button: i32) {
        self.with_stage(|stage| stage.touch(place(button)));
    }

    pub(crate) fn touch_sound_entry(self: Pin<&mut Self>, entry: i32) {
        self.with_stage(|stage| stage.touch_entry(place(entry)));
    }

    pub(crate) fn take_out(self: Pin<&mut Self>, upcoming: i32) {
        self.with_stage(|stage| stage.take_out(place(upcoming)));
    }

    pub(crate) fn seek_sound(self: Pin<&mut Self>, part: f64) {
        self.with_stage(|stage| {
            stage.slide(part);
            stage.arrive();
        });
    }

    /// The player leaves: where they are in a book is kept.
    pub(crate) fn keep_sound(self: Pin<&mut Self>) {
        self.with_stage(Stage::keep_place);
    }

    fn take_report(mut self: Pin<&mut Self>, report: Report) {
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return;
        };
        let before = sound.stage.song().cloned();
        let only_goes_on = matches!(report, Report::Reached(..));
        sound.stage.take(report, Instant::now());
        let is_same = only_goes_on && sound.stage.song() == before.as_ref();
        self.tell_sound(!is_same);
    }

    fn with_stage(mut self: Pin<&mut Self>, act: impl FnOnce(&mut Stage)) {
        if let Some(sound) = &mut self.as_mut().rust_mut().stage {
            act(&mut sound.stage);
            self.tell_sound(true);
        }
    }

    /// Does what is asked of the threads, and tells the views what changed, maybe in what
    /// is listed too.
    fn tell_sound(mut self: Pin<&mut Self>, with_entries: bool) {
        let there = self.qt_thread();
        let Some(sound) = &mut self.as_mut().rust_mut().stage else {
            return;
        };
        let mut is_kept = false;
        for errand in sound.stage.take_errands() {
            match errand {
                Errand::Play(order) => {
                    let player = Arc::clone(&sound.player);
                    sound.worker.run(move || {
                        let mut player = player.lock().unwrap_or_else(PoisonError::into_inner);
                        player.obey(order);
                    });
                }
                Errand::Keep(book, bookmark) => {
                    let songs = Arc::clone(&sound.songs);
                    is_kept = true;
                    sound.worker.run(move || {
                        if let Err(error) = songs.keep(book, bookmark) {
                            warn!(%error, "the place in a book is not kept");
                        }
                    });
                }
                Errand::FindWords(track) => {
                    let there = there.clone();
                    sound.reader.run(move || {
                        let words = track.lyrics().unwrap_or_else(|error| {
                            warn!(%error, "the words of a song are not read");
                            None
                        });
                        // The window may have closed.
                        let _ = there.queue(move |space| {
                            space.with_stage(|stage| stage.learn(&track, words));
                        });
                    });
                }
            }
        }
        let signs = sound.stage.take_signs();
        let leaves = signs.contains(&Sign::Leave);
        sound.is_shown &= !leaves;
        let is_shown = sound.is_shown;
        let stage = &sound.stage;
        let (place, entries) = (stage.position(), with_entries.then(|| told_entries(stage)));
        let mut told = told_stage(stage);
        if let Some(track) = self.stage.as_ref().and_then(|it| it.stage.song()) {
            told.insert(
                "cover".into(),
                self.picture(&Id::Song(track.song().id.clone()), Picture::Cover, ""),
            );
        }
        self.as_mut().set_sound(told);
        if let Some(entries) = entries {
            self.as_mut().set_sound_entries(entries);
        }
        self.as_mut().set_sound_place(place);
        if is_shown {
            self.as_mut().set_shown(ffi::Shown::SoundShows);
        } else if leaves {
            self.as_mut().show();
        }
        if leaves && is_kept {
            self.as_mut().read_again();
        }
        for sign in signs {
            if let Sign::Nudge(Some(direction)) = sign {
                self.as_mut().nudged(shown_direction(direction));
            }
        }
    }
}

/// What plays, and the controls over it. `focus` is the place of a button, or of an entry of
/// what is listed; -1 for the bar.
fn told_stage(stage: &Stage) -> Map {
    let Some(track) = stage.song() else {
        return Map::default();
    };
    let song = track.song();
    let buttons = stage.buttons();
    let button = buttons.iter().position(|it| *it == stage.control());
    let (upcoming, is_on_removal) = stage.queue_focus();
    let (face, focus) = match (stage.choice(), stage.face()) {
        (Some((Choice::Speed, focus)), _) => (ffi::Face::SpeedFace, Some(focus)),
        (Some((Choice::Timer, focus)), _) => (ffi::Face::TimerFace, Some(focus)),
        (None, Face::Cover) => (ffi::Face::CoverFace, button),
        (None, Face::Words) => (ffi::Face::WordsFace, stage.line()),
        (None, Face::Queue) => (ffi::Face::QueueFace, Some(upcoming)),
        (None, Face::Chapters) => (ffi::Face::ChaptersFace, Some(stage.chapter_focus())),
    };
    let buttons = buttons.into_iter();
    let buttons = buttons.map(|button| QVariant::from(&shown_control(button).repr));
    let mut told = map([
        ("name", text(&song.title)),
        ("by", text(song.artist.as_deref().unwrap_or_default())),
        ("album", text(song.album.as_deref().unwrap_or_default())),
        ("isBook", QVariant::from(&stage.listening().is_some())),
        ("playing", QVariant::from(&stage.is_playing())),
        ("length", QVariant::from(&stage.length())),
        ("face", QVariant::from(&face.repr)),
        ("focus", focus.map_or(QVariant::from(&-1), number)),
        ("onRemoval", QVariant::from(&is_on_removal)),
        ("onLine", QVariant::from(&stage.is_on_line())),
        (
            "timed",
            QVariant::from(&stage.words().is_some_and(Lyrics::is_timed)),
        ),
        ("buttons", list(buttons)),
        ("shuffled", QVariant::from(&stage.queue().is_shuffled())),
        (
            "repeats",
            QVariant::from(&(stage.queue().repeat != queue::Repeat::Off)),
        ),
        (
            "repeatsOne",
            QVariant::from(&(stage.queue().repeat == queue::Repeat::One)),
        ),
    ]);
    if let Some(listening) = stage.listening() {
        told.insert("speed".into(), QVariant::from(&listening.speed()));
        told.insert("chapter".into(), number(listening.chapter()));
        told.insert("chapters".into(), number(listening.book().chapters().len()));
        let title = listening.current().and_then(|it| it.title.as_deref());
        told.insert("chapterName".into(), text(title.unwrap_or_default()));
        told.insert("left".into(), minutes(listening.left().as_secs()));
        if let Some(wait) = listening.wait() {
            told.insert("wait".into(), minutes(wait.as_secs()));
        }
    } else if let Some(line) = stage.sung() {
        told.insert("sung".into(), number(line));
    }
    told
}

/// Those that are begun count.
fn minutes(seconds: u64) -> QVariant {
    number(usize::try_from(seconds.div_ceil(60)).unwrap_or(usize::MAX))
}

/// What is chosen among, or the words, or what comes next: the songs, or all the chapters of
/// a book.
fn told_entries(stage: &Stage) -> List {
    let entries: Vec<QVariant> = match (stage.choice(), stage.face(), stage.listening()) {
        (Some((Choice::Speed, _)), ..) => {
            let speeds = SPEEDS.iter();
            speeds
                .map(|speed| QVariant::from(&map([("speed", QVariant::from(speed))])))
                .collect()
        }
        (Some((Choice::Timer, _)), ..) => {
            let timers = timer::CHOICES.iter().map(|until| match until {
                Until::After(wait) => map([("minutes", minutes(wait.as_secs()))]),
                Until::Chapter => map([("atChapter", QVariant::from(&true))]),
            });
            timers
                .chain([Map::default()])
                .map(|it| QVariant::from(&it))
                .collect()
        }
        (None, Face::Words, _) => {
            let lines = stage.words().map_or(&[][..], Lyrics::lines);
            lines.iter().map(|line| text(&line.text)).collect()
        }
        (None, _, Some(listening)) => {
            let chapters = listening.book().chapters().iter();
            let chapters = chapters.map(|chapter| {
                map([
                    ("name", text(chapter.title.as_deref().unwrap_or_default())),
                    ("length", QVariant::from(&chapter.length.as_secs_f64())),
                ])
            });
            chapters.map(|it| QVariant::from(&it)).collect()
        }
        (None, _, None) => {
            let songs = stage.queue().upcoming().map(|track| {
                let song = track.song();
                map([
                    ("name", text(&song.title)),
                    ("by", text(song.artist.as_deref().unwrap_or_default())),
                    ("length", QVariant::from(&song.length.as_secs_f64())),
                ])
            });
            songs.map(|it| QVariant::from(&it)).collect()
        }
    };
    QList::from(entries)
}

fn shown_control(control: Control) -> ffi::SoundControl {
    match control {
        Control::Shuffle => ffi::SoundControl::Shuffle,
        Control::Previous => ffi::SoundControl::PreviousPart,
        // The bar is over the buttons.
        Control::Play | Control::Position | Control::Show(Face::Cover) => {
            ffi::SoundControl::PlayOrPause
        }
        Control::Next => ffi::SoundControl::NextPart,
        Control::Repeat => ffi::SoundControl::Repeat,
        Control::Show(Face::Words) => ffi::SoundControl::ShowWords,
        Control::Show(Face::Queue) => ffi::SoundControl::ShowQueue,
        Control::Show(Face::Chapters) => ffi::SoundControl::ShowChapters,
        Control::Choose(Choice::Speed) => ffi::SoundControl::ChooseSpeed,
        Control::Choose(Choice::Timer) => ffi::SoundControl::ChooseTimer,
    }
}
