//! What the player types to look for a podcast, and what comes of it.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::thread;

use bathynomos_audio_core::server::Trouble;
use bathynomos_controller::buttons::Button;
use bathynomos_design::bridge::Direction as Shown;
use bathynomos_design::navigation::Direction;
use bathynomos_design::text_entry::{
    self, Arrangement, Button as Key, Charset, HardwareKey, Input, Kind, Limit, Reply, Request,
    TextEntry, TextEntryView, TouchPhase,
};
use bathynomos_kit::worker::Worker;
use bathynomos_media::page::About;
use bathynomos_media::title::{Id, Title};
use bathynomos_media::{Answer, NotFollowed, Podcasts};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use tracing::warn;

use crate::book::shown_direction;
use crate::bridge::{MediaSpace, ffi};
use crate::space::MediaSpaceRust;

/// Longer than any name or address, in characters.
const LONGEST: usize = 256;

pub struct Search {
    podcasts: Arc<Podcasts>,
    /// Reads and keeps the podcasts of this device, which never waits for a server.
    worker: Worker,
    /// What is typed, which stays under the page of what it found.
    entry: Option<TextEntry>,
    /// How many times something was looked for.
    asked: u64,
    /// The one that the player waits for: what answers the others comes too late.
    awaited: Option<u64>,
}

impl MediaSpace {
    /// Has the podcasts of the directories, and those that are followed, come to the pages.
    pub(crate) fn open_search(mut self: Pin<&mut Self>, podcasts: Arc<Podcasts>) -> io::Result<()> {
        self.as_mut().rust_mut().search = Some(Search {
            podcasts,
            worker: Worker::new("search")?,
            entry: None,
            asked: 0,
            awaited: None,
        });
        Ok(())
    }

    pub(crate) fn begin_search(mut self: Pin<&mut Self>) {
        let request = Request {
            text: String::new(),
            kind: Kind::Text,
            min_chars: 1,
            max: Limit::Chars(LONGEST),
            charset: Charset::Any,
        };
        let lectern = self.lectern.as_ref();
        let arrangement = lectern.map_or(Arrangement::Qwerty, |it| it.arrangement());
        if let Some(search) = &mut self.as_mut().rust_mut().search {
            search.entry = Some(TextEntry::new(request, arrangement));
            search.awaited = None;
        }
        self.as_mut().set_search_trouble(ffi::Trouble::NoTrouble);
        self.show_search();
    }

    /// Gives a press to the keyboard of the screen. Tells whether it is there.
    pub(crate) fn press_search(self: Pin<&mut Self>, button: Button) -> bool {
        let is_searching = self.is_searching();
        if is_searching {
            self.type_in(Input::Pressed(key(button)));
        }
        is_searching
    }

    pub(crate) fn release_search(self: Pin<&mut Self>, button: Button) -> bool {
        let is_searching = self.is_searching();
        if is_searching {
            self.type_in(Input::Released(key(button)));
        }
        is_searching
    }

    pub(crate) fn tick_search(self: Pin<&mut Self>) {
        let due = self.entry().and_then(TextEntry::next_deadline_ms);
        if due.is_some_and(|due| due <= self.now_ms()) {
            self.type_in(Input::Tick);
        }
    }

    pub(crate) fn type_key(
        mut self: Pin<&mut Self>,
        key: HardwareKey,
        text: &QString,
        pressed: bool,
    ) {
        for input in Input::of_key(key, &text.to_string(), pressed) {
            self.as_mut().type_in(input);
        }
    }

    pub(crate) fn touch_keyboard(
        self: Pin<&mut Self>,
        finger: i32,
        phase: TouchPhase,
        x: f64,
        y: f64,
    ) {
        self.type_in(Input::Touch {
            finger,
            phase: phase.into(),
            x,
            y,
        });
    }

    pub(crate) fn place_caret(self: Pin<&mut Self>, position: i32) {
        if let Some(entry) = self.entry() {
            let place = text_entry::char_index(&entry.text(), position);
            self.type_in(Input::PlaceCaret(place));
        }
    }

    pub(crate) fn type_in(mut self: Pin<&mut Self>, input: Input) {
        // A dialog is over the keyboard.
        if self.trouble != ffi::Trouble::NoTrouble && input.is_press() {
            let closes = [Input::Pressed(Key::Accept), Input::Pressed(Key::Back)];
            if closes.contains(&input) || matches!(input, Input::Done | Input::Cancel) {
                self.forget_trouble();
            }
            return;
        }
        let now = self.now_ms();
        let Some(search) = &mut self.as_mut().rust_mut().search else {
            return;
        };
        if search.awaited.is_some() && input != Input::Tick {
            if matches!(input, Input::Pressed(Key::Back) | Input::Cancel) {
                search.awaited = None;
                self.show_search();
            }
            return;
        }
        let Some(entry) = &mut search.entry else {
            return;
        };
        let before = entry.given_back();
        let reply = entry.handle(now, input);
        let has_changed = entry.given_back() != before;
        match reply {
            // A keyboard that fills its page has no other side.
            Reply::Nothing | Reply::SideChanged => {}
            Reply::Boundary(direction) => {
                let direction = direction.map_or(Shown::InPlace.repr, shown_direction);
                self.as_mut().nudged(direction);
            }
            Reply::Arranged(arrangement) => {
                if let Some(lectern) = &mut self.as_mut().rust_mut().lectern {
                    lectern.arrange(arrangement);
                }
            }
            Reply::Cancelled => search.entry = None,
            Reply::Done(words) => {
                // It stays there until the answer, and after it when nothing is found.
                entry.handle(now, Input::ReleaseAll);
                self.as_mut().find(words);
            }
        }
        if has_changed {
            self.as_mut().set_search_trouble(ffi::Trouble::NoTrouble);
        }
        self.show_search();
    }

    fn find(mut self: Pin<&mut Self>, words: String) {
        let there = self.qt_thread();
        let Some(search) = &mut self.as_mut().rust_mut().search else {
            return;
        };
        search.asked += 1;
        let number = search.asked;
        search.awaited = Some(number);
        let podcasts = Arc::clone(&search.podcasts);
        let is_asked = wait(move || {
            let found = podcasts.find(&words);
            // The window may have closed, here and below.
            let _ = there.queue(move |space| space.learn_found(number, words, found));
        });
        if !is_asked {
            search.awaited = None;
        }
        self.set_search_trouble(if is_asked {
            ffi::Trouble::NoTrouble
        } else {
            ffi::Trouble::Failed
        });
    }

    fn learn_found(
        mut self: Pin<&mut Self>,
        number: u64,
        words: String,
        found: Result<Answer, Trouble>,
    ) {
        let mut state = self.as_mut().rust_mut();
        let awaited = state.search.as_mut().map(|it| &mut it.awaited);
        if awaited
            .and_then(|it| it.take_if(|it| *it == number))
            .is_none()
        {
            return;
        }
        match found {
            Ok(Answer::At(title)) => {
                let outcome = state.space.show_title(title);
                self.as_mut().follow(outcome);
            }
            Ok(Answer::Named(found)) if !found.is_empty() => {
                if let Some(search) = &state.search {
                    search.podcasts.show(&found);
                }
                state.space.show_found(words, found);
            }
            Ok(Answer::Named(_)) | Err(Trouble::NoServer) => {
                self.as_mut().set_search_trouble(ffi::Trouble::NoPodcast);
            }
            Err(Trouble::Unreachable) => {
                self.as_mut().set_search_trouble(ffi::Trouble::Unreachable);
            }
            Err(_) => self.as_mut().set_search_trouble(ffi::Trouble::Failed),
        }
        self.show_search();
    }

    /// Has the feed tell of its podcast.
    pub(crate) fn look_at_podcast(self: Pin<&mut Self>, address: String) {
        let there = self.qt_thread();
        let Some(search) = &self.search else {
            return;
        };
        let podcasts = Arc::clone(&search.podcasts);
        // The page tells less until then.
        let _ = wait(move || match podcasts.look_at(&address) {
            Ok(told) => {
                let _ = there.queue(move |mut space| {
                    let id = Id::FoundPodcast(address);
                    space.as_mut().rust_mut().space.tell(&id, &told);
                    space.show();
                });
            }
            Err(trouble) => warn!(?trouble, "a podcast that was found is not read"),
        });
    }

    pub(crate) fn follow_podcast(mut self: Pin<&mut Self>, id: Id) {
        let there = self.qt_thread();
        let (Some(search), Id::FoundPodcast(address)) = (&self.search, &id) else {
            return;
        };
        if self.following {
            return;
        }
        let (podcasts, address) = (Arc::clone(&search.podcasts), address.clone());
        let is_asked = wait(move || {
            let followed = podcasts.follow(&address);
            let _ = there.queue(move |mut space| {
                space.as_mut().set_following(false);
                match followed {
                    Ok(title) => space.rename(&id, &title),
                    Err(NotFollowed::Absent) => space.set_trouble(ffi::Trouble::NotFollowed),
                    Err(NotFollowed::NotKept) => space.set_trouble(ffi::Trouble::NotKept),
                }
            });
        });
        self.as_mut().set_following(is_asked);
        if !is_asked {
            self.set_trouble(ffi::Trouble::NotFollowed);
        }
    }

    pub(crate) fn unfollow_podcast(self: Pin<&mut Self>, id: Id) {
        let there = self.qt_thread();
        let (Some(search), Id::Podcast(shelf)) = (&self.search, id.clone()) else {
            return;
        };
        let podcasts = Arc::clone(&search.podcasts);
        search.worker.run(move || {
            let left = podcasts.unfollow(&shelf);
            let _ = there.queue(move |mut space| match left {
                Ok(Some(title)) => {
                    space.as_mut().close_podcast(&shelf);
                    space.rename(&id, &title);
                }
                Ok(None) => space.read_again(),
                Err(error) => {
                    warn!(%error, "a podcast is still followed");
                    space.set_trouble(ffi::Trouble::NotKept);
                }
            });
        });
    }

    /// Plays a podcast, or one of its episodes. Tells whether it is one; what already plays
    /// is left to [`listen`](Self::listen).
    pub(crate) fn hear_podcast(self: Pin<&mut Self>, title: &Title) -> bool {
        let there = self.qt_thread();
        let is_one = matches!(title.page(), Id::Podcast(_)) && !self.is_heard(title);
        let Some(search) = self.search.as_ref().filter(|_| is_one) else {
            return false;
        };
        let (podcasts, title) = (Arc::clone(&search.podcasts), title.clone());
        search.worker.run(move || {
            let heard = podcasts.heard(&title);
            let _ = there.queue(move |space| match heard {
                Some(heard) => space.hear(heard),
                None => space.read_again(),
            });
        });
        true
    }

    /// Puts a title in place of another on every page.
    fn rename(mut self: Pin<&mut Self>, id: &Id, title: &Title) {
        let mut state = self.as_mut().rust_mut();
        state.space.rename(id, title);
        let is_seen = state.space.page().is_of(&title.id);
        if let Some(search) = state.search.as_mut().filter(|_| is_seen) {
            // What was looked for is there.
            search.entry = None;
            search.awaited = None;
        }
        self.as_mut().show_search();
        if let Id::FoundPodcast(address) = &title.id {
            self.as_mut().look_at_podcast(address.clone());
        }
        self.read_again();
    }

    pub(crate) fn text_entry(&self) -> *mut TextEntryView {
        self.text_entry.as_mut_ptr()
    }

    /// Tells the views what is typed.
    fn show_search(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        let MediaSpaceRust {
            search, text_entry, ..
        } = &mut *state;
        let entry = search.as_ref().and_then(|it| it.entry.as_ref());
        let is_waiting = search.as_ref().is_some_and(|it| it.awaited.is_some());
        if let Some(view) = text_entry.as_mut() {
            view.publish(entry);
        }
        self.as_mut().set_searching(is_waiting);
        self.as_mut().look_at_repeats();
        self.show();
    }
}

impl MediaSpaceRust {
    /// Whether the keyboard of the screen is over the pages.
    pub(crate) fn is_searching(&self) -> bool {
        self.entry().is_some() && matches!(self.space.page().about, About::Medium(_))
    }

    pub(crate) fn search_ticks(&self) -> bool {
        self.entry()
            .is_some_and(|it| it.next_deadline_ms().is_some())
    }

    fn entry(&self) -> Option<&TextEntry> {
        self.search.as_ref()?.entry.as_ref()
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Does what waits for a server apart from all the rest: one that does not answer holds
/// nothing else, even once the player gave up.
/// Tells whether it has begun.
fn wait(job: impl FnOnce() + Send + 'static) -> bool {
    let started = thread::Builder::new().name("search".into()).spawn(job);
    started
        .inspect_err(|error| warn!(%error, "a server of podcasts is not asked"))
        .is_ok()
}

/// What a button does on the keyboard of the screen.
fn key(button: Button) -> Key {
    match button {
        Button::Up => Key::Move(Direction::Up),
        Button::Down => Key::Move(Direction::Down),
        Button::Left => Key::Move(Direction::Left),
        Button::Right => Key::Move(Direction::Right),
        Button::Confirm => Key::Accept,
        Button::Back => Key::Back,
        Button::Action => Key::Action,
        Button::Context => Key::Context,
        Button::Menu => Key::Option,
        Button::Previous => Key::L1,
        Button::Next => Key::R1,
        Button::LeftTrigger => Key::L2,
        Button::RightTrigger => Key::R2,
    }
}
