//! What the views see of the film that plays, and what they tell of a finger on it.

use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use bathynomos_controller::buttons::{Button, Device};
use bathynomos_film_core::language::{Language, Names};
use bathynomos_film_core::playback::{Command, Control, Offer, OpenList, Side, Touch};
use bathynomos_film_core::thumbnails::{self, Thumbnails};
use bathynomos_film_core::tracks::{List as Tracklist, Purpose, Row};
use bathynomos_media::screening::{Change, Cinema, News, Screening};
use bathynomos_media::title::{Id, Title};
use bathynomos_media::{FilmReader, Films};
use cxx::UniquePtr;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QQmlEngine, QUrl, QVariant};

use crate::book::place;
use crate::bridge::{MediaSpace, ffi};
use crate::language;
use crate::pictures::{self, MOMENTS};
use crate::screen::{FilmScreen, Listener, Shown, new_film_screen};
use crate::space::tell_number;
use crate::told::{List, Map, list, map, number, text};

/// The pictures of the bar of the film of this number.
type Moments = Arc<Mutex<(u64, Arc<Thumbnails>)>>;

/// Where the films play, and are seen.
pub struct Room {
    cinema: Cinema,
    screen: UniquePtr<FilmScreen>,
    moments: Moments,
    names: Names,
}

/// What plays the films.
pub struct Equipment {
    pub films: Arc<Films>,
    pub reader: Arc<FilmReader>,
    /// That of [`bathynomos_player::process::PROGRAM`].
    pub program: PathBuf,
}

impl MediaSpace {
    /// Has the films play in the pages, whose language is that of `locale`, and the views of
    /// `engine` get their pictures.
    pub fn open_films(
        mut self: Pin<&mut Self>,
        equipment: Equipment,
        locale: &str,
        engine: Pin<&mut QQmlEngine>,
    ) -> io::Result<()> {
        let (there, screen_there) = (self.qt_thread(), self.qt_thread());
        let chip_there = self.qt_thread();
        let Equipment {
            films,
            reader,
            program,
        } = equipment;
        let cinema = Cinema::new(
            films,
            reader,
            program,
            Language::read(&locale.replace('_', "-")),
            move |film, news| {
                // The window may have closed, here and below.
                let _ = there.queue(move |space| space.take_news(film, news));
            },
            move |film, picture| {
                let _ = screen_there.queue(move |space| space.show_picture(film, picture));
            },
        )?;
        let mut screen = new_film_screen(Box::new(Listener(Box::new(move |chip| {
            let _ = chip_there.queue(move |space| {
                space.with_cinema(|cinema| cinema.draw_on(chip));
            });
        }))));
        let moments = Moments::default();
        pictures::provide_moments(engine, Arc::clone(&moments));
        let object = screen.pin_mut().object();
        self.as_mut().rust_mut().room = Some(Room {
            cinema,
            screen,
            moments,
            names: language::names(locale),
        });
        self.set_film_screen(object);
        Ok(())
    }

    /// Plays a title, and shows it. Tells whether it is one that is watched.
    pub(crate) fn watch(mut self: Pin<&mut Self>, title: &Title) -> bool {
        if !matches!(title.id, Id::Film(_) | Id::Series(_) | Id::Episode(_)) {
            return false;
        }
        let Some(room) = &mut self.as_mut().rust_mut().room else {
            return false;
        };
        room.cinema.play(title.clone());
        self.as_mut().hush();
        self.tell_film(Change::All);
        true
    }

    pub(crate) fn is_watching(&self) -> bool {
        let room = self.room.as_ref();
        room.is_some_and(|room| room.cinema.screening().is_some())
    }

    /// Gives a press to the film. Tells whether there is one.
    pub(crate) fn press_film(self: Pin<&mut Self>, device: Device, button: Button) -> bool {
        let is_watching = self.is_watching();
        if is_watching {
            self.with_cinema(|cinema| cinema.press(device, button));
        }
        is_watching
    }

    pub(crate) fn release_film(self: Pin<&mut Self>, device: Device, button: Button) -> bool {
        let is_watching = self.is_watching();
        if is_watching {
            self.with_cinema(|cinema| cinema.release(device, button));
        }
        is_watching
    }

    /// A finger on what goes back: it closes what is open over the film, then leaves it.
    pub(crate) fn leave_film(self: Pin<&mut Self>) {
        self.touch_screen(Touch::Back);
    }

    /// The system shows something else: the film waits.
    pub(crate) fn suspend_film(self: Pin<&mut Self>) {
        self.with_cinema(|cinema| cinema.command(Command::Pause));
    }

    pub(crate) fn tick_film(self: Pin<&mut Self>) {
        if self.is_watching() {
            self.with_cinema(Cinema::tick);
        }
    }

    pub(crate) fn fit_film(self: Pin<&mut Self>, width: f64, height: f64) {
        self.with_cinema(|cinema| {
            cinema.fit(width, height);
            Change::Nothing
        });
    }

    /// `side` is negative at the left of the film, and positive at its right.
    pub(crate) fn touch_film(self: Pin<&mut Self>, side: i32) {
        let side = match side.signum() {
            -1 => Some(Side::Left),
            1 => Some(Side::Right),
            _ => None,
        };
        self.touch_screen(Touch::Film(side));
    }

    pub(crate) fn touch_film_button(self: Pin<&mut Self>, button: i32) {
        let screening = self.room.as_ref().and_then(|room| room.cinema.screening());
        let controls = screening.map(|screening| screening.playback().controls());
        let control = controls.and_then(|controls| controls.get(place(button)).copied());
        if let Some(control) = control {
            self.touch_screen(Touch::Control(control));
        }
    }

    pub(crate) fn seek_film(self: Pin<&mut Self>, position: f64) {
        self.touch_screen(Touch::Seek(position));
    }

    pub(crate) fn arrive_in_film(self: Pin<&mut Self>, is_wanted: bool) {
        self.touch_screen(if is_wanted {
            Touch::SeekEnd
        } else {
            Touch::SeekCancel
        });
    }

    pub(crate) fn touch_film_entry(self: Pin<&mut Self>, entry: i32) {
        let screening = self.room.as_ref().and_then(|room| room.cinema.screening());
        let has_list = screening.is_some_and(|it| it.playback().open_list().is_some());
        let entry = place(entry);
        self.touch_screen(if has_list {
            Touch::Row(entry)
        } else {
            Touch::Dial(entry)
        });
    }

    pub(crate) fn scroll_film_entries(self: Pin<&mut Self>) {
        self.touch_screen(Touch::Scroll);
    }

    pub(crate) fn answer_offer(self: Pin<&mut Self>, is_wanted: bool) {
        let screening = self.room.as_ref().and_then(|room| room.cinema.screening());
        let offer = screening.and_then(|screening| screening.playback().offer());
        let touch = match offer {
            Some(_) if !is_wanted => Touch::Decline,
            Some(Offer::SkipIntro) => Touch::Control(Control::SkipIntro),
            Some(Offer::Next(_)) => Touch::Control(Control::Next),
            None => return,
        };
        self.touch_screen(touch);
    }

    /// The address of the picture of the bar at this place, or none while it is not made.
    pub(crate) fn moment_at(&self, moment: i32) -> QUrl {
        let Some(room) = &self.room else {
            return QUrl::default();
        };
        let screening = room.cinema.screening();
        // A view that goes away has no place any more.
        let thumbnail = usize::try_from(moment).ok().zip(screening);
        let is_made = thumbnail.is_some_and(|(at, it)| it.thumbnails().get(at).is_some());
        if !is_made {
            return QUrl::default();
        }
        let film = room.cinema.number();
        QUrl::from(format!("image://{MOMENTS}/{film}-{moment}").as_str())
    }

    fn touch_screen(self: Pin<&mut Self>, touch: Touch) {
        self.with_cinema(|cinema| cinema.touch(touch));
    }

    fn take_news(self: Pin<&mut Self>, film: u64, news: News) {
        self.with_cinema(|cinema| cinema.take(film, news));
    }

    fn show_picture(
        mut self: Pin<&mut Self>,
        film: u64,
        picture: bathynomos_player::surfaces::Picture,
    ) {
        if let Some(room) = &mut self.as_mut().rust_mut().room
            && room.cinema.screening().is_some()
            && room.cinema.number() == film
        {
            room.screen.pin_mut().show(Box::new(Shown(picture)));
        }
    }

    fn with_cinema(mut self: Pin<&mut Self>, act: impl FnOnce(&mut Cinema) -> Change) {
        if let Some(room) = &mut self.as_mut().rust_mut().room {
            let change = act(&mut room.cinema);
            self.tell_film(change);
        }
    }

    /// Tells the views what changed.
    fn tell_film(mut self: Pin<&mut Self>, change: Change) {
        if change == Change::Nothing {
            return;
        }
        if let Change::Thumbnail(moment) = change {
            self.moment_made(i32::try_from(moment).unwrap_or(-1));
            return;
        }
        let Some(room) = &mut self.as_mut().rust_mut().room else {
            return;
        };
        let Some(screening) = room.cinema.screening() else {
            room.screen.pin_mut().clear();
            *room.moments.lock().unwrap_or_else(PoisonError::into_inner) = Default::default();
            self.as_mut().set_film(Map::default());
            self.as_mut().set_film_entries(List::default());
            self.as_mut().look_at_repeats();
            self.as_mut().show();
            self.read_again();
            return;
        };
        let position = screening.playback().position();
        self.as_mut().set_film_place(position);
        if change == Change::Place {
            return;
        }
        let Some(room) = &self.room else {
            return;
        };
        let Some(screening) = room.cinema.screening() else {
            return;
        };
        *room.moments.lock().unwrap_or_else(PoisonError::into_inner) =
            (room.cinema.number(), Arc::clone(screening.thumbnails()));
        let (told, entries) = (
            self.told_film(screening),
            self.told_film_entries(screening, &room.names),
        );
        self.as_mut().set_film(told);
        self.as_mut().set_film_entries(entries);
        self.as_mut().look_at_repeats();
        self.set_shown(ffi::Shown::FilmShows);
    }

    pub(crate) fn film_ticks(&self) -> bool {
        let screening = self.room.as_ref().and_then(|room| room.cinema.screening());
        screening.is_some_and(|screening| screening.playback().ticking())
    }

    /// What plays, and the controls over it. Positions are seconds, and -1 stands for none.
    /// `focus` is the place of a button, or of an entry of what is listed; -1 for the bar.
    fn told_film(&self, screening: &Screening) -> Map {
        let playback = screening.playback();
        let position = |position: Option<f64>| QVariant::from(&position.unwrap_or(-1.0));
        let flag = |flag: bool| QVariant::from(&flag);
        let title = screening.title();
        let (controls, button) = screening.focus();
        let list_of = playback.open_list();
        let focus = match (list_of, playback.chosen()) {
            (Some(open), _) => Some(open.row),
            (None, Some(episode)) => Some(episode),
            (None, None) => button,
        };
        let face = match (list_of.map(|open| open.list), playback.chosen()) {
            (Some(Tracklist::Voices), _) => ffi::FilmFace::VoicesFace,
            (Some(Tracklist::Subtitles), _) => ffi::FilmFace::SubtitlesFace,
            (Some(Tracklist::SecondSubtitles), _) => ffi::FilmFace::SecondSubtitlesFace,
            (None, Some(_)) => ffi::FilmFace::EpisodesFace,
            (None, None) if playback.target().is_some() => ffi::FilmFace::SearchFace,
            (None, None) if playback.focus().is_some() => ffi::FilmFace::ButtonsFace,
            (None, None) => ffi::FilmFace::BareFace,
        };
        let buttons = controls.into_iter();
        let buttons = buttons.map(|control| QVariant::from(&shown_control(control).repr));
        let mut told = map([
            ("name", text(&title.name)),
            ("by", text(&title.by)),
            ("visible", flag(screening.is_visible())),
            (
                "waiting",
                flag(playback.is_late() || !screening.is_visible()),
            ),
            ("failed", flag(screening.has_failed())),
            ("paused", flag(playback.paused())),
            ("length", QVariant::from(&playback.length())),
            ("seekable", flag(playback.seekable())),
            ("target", position(playback.target())),
            ("held", flag(playback.held())),
            ("mark", position(playback.mark())),
            ("awaitsTap", flag(playback.awaits_tap())),
            ("skipped", number(playback.skipped().unwrap_or_default())),
            ("face", QVariant::from(&face.repr)),
            ("focus", focus.map_or(QVariant::from(&-1), number)),
            ("buttons", list(buttons)),
            ("moments", number(screening.thumbnails().count())),
            (
                "momentShape",
                QVariant::from(&screening.thumbnails().proportions().unwrap_or(16.0 / 9.0)),
            ),
            ("scenes", list(playback.scenes().iter().map(QVariant::from))),
        ]);
        tell_number(&mut told, title.number.as_ref());
        if let Some(target) = playback.target() {
            told.insert("moment".into(), number(thumbnails::index_at(target)));
            if let Some(scene) = playback.scene(target) {
                told.insert("scene".into(), number(scene));
            }
        }
        if let Some(current) = playback.current() {
            told.insert("current".into(), number(current));
        }
        let missing = playback.tracks().missing_voices();
        if let (Some(missing), Some(room)) = (missing, &self.room) {
            told.insert("missingVoices".into(), text(&room.names.name(missing)));
        }
        match playback.offer() {
            None => {}
            Some(Offer::SkipIntro) => {
                told.insert("offersIntro".into(), flag(true));
            }
            Some(Offer::Next(offer)) => {
                told.insert("declines".into(), flag(offer.declines));
                if let Some(next) = screening.next() {
                    told.insert("next".into(), self.told_episode(next));
                }
                if let Some(left) = offer.left {
                    told.insert("nextIn".into(), number(left));
                }
            }
        }
        told
    }

    /// The lines of the list that is open, or the episodes.
    fn told_film_entries(&self, screening: &Screening, names: &Names) -> List {
        let playback = screening.playback();
        let entries: Vec<_> = if let Some(open) = playback.open_list() {
            let rows = playback.rows(open).into_iter();
            rows.map(|row| QVariant::from(&told_row(screening, open, row, names)))
                .collect()
        } else if playback.chosen().is_some() {
            let episodes = screening.episodes().iter();
            episodes.map(|episode| self.told_episode(episode)).collect()
        } else {
            Vec::new()
        };
        QList::from(entries)
    }

    fn told_episode(&self, episode: &Title) -> QVariant {
        let mut told = map([
            ("name", text(&episode.name)),
            ("by", text(&episode.by)),
            ("cover", self.cover(episode)),
        ]);
        tell_number(&mut told, episode.number.as_ref());
        QVariant::from(&told)
    }
}

/// A line of a list of tracks: whether it is the `current` one, its `kind`, and for a track
/// its `language`, its `title` when the rest does not tell it from another, and what it is
/// for. `chosen` tells that the line stands for something that is on.
fn told_row(screening: &Screening, open: OpenList, row: Row, names: &Names) -> Map {
    let tracks = screening.playback().tracks();
    let flag = |flag: bool| QVariant::from(&flag);
    let told = |kind: ffi::TrackRow| {
        map([
            ("kind", QVariant::from(&kind.repr)),
            ("current", flag(tracks.is_current(open.list, row))),
        ])
    };
    let place = match row {
        Row::NoSubtitles => return told(ffi::TrackRow::NoTrack),
        Row::SecondSubtitles => {
            let mut told = told(ffi::TrackRow::SecondLanguage);
            if let Some(second) = tracks.second_track() {
                told.insert("chosen".into(), flag(true));
                if let Some(language) = &second.language {
                    told.insert("language".into(), text(&names.name(language)));
                }
            }
            return told;
        }
        Row::ClearVoices => {
            let mut told = told(ffi::TrackRow::ClearVoices);
            told.insert("chosen".into(), flag(tracks.has_clear_voices()));
            return told;
        }
        Row::AllLanguages => return told(ffi::TrackRow::AllLanguages),
        Row::Track(place) => place,
    };
    let mut told = told(ffi::TrackRow::OneTrack);
    let Some(track) = tracks.track(open.list, place) else {
        return told;
    };
    if let Some(language) = &track.language {
        told.insert("language".into(), text(&names.name(language)));
    }
    if track.language.is_none() || tracks.has_a_twin(open.list, track, names) {
        told.insert("title".into(), text(&track.title));
    }
    if let Some(place) = tracks.number(open.list, track, names) {
        told.insert("number".into(), number(place));
    }
    told.insert("partial".into(), flag(track.is_partial));
    told.insert("original".into(), flag(tracks.is_original(track)));
    told.insert("impaired".into(), flag(track.purpose == Purpose::Impaired));
    told.insert(
        "commentary".into(),
        flag(track.purpose == Purpose::Commentary),
    );
    told.insert("channels".into(), number(track.channels));
    told
}

fn shown_control(control: Control) -> ffi::FilmControl {
    match control {
        Control::SkipIntro => ffi::FilmControl::SkipIntro,
        Control::Restart => ffi::FilmControl::StartOver,
        Control::Next => ffi::FilmControl::NextEpisode,
        Control::Episodes | Control::Channels => ffi::FilmControl::ShowEpisodes,
        Control::Tracks(Tracklist::Voices) => ffi::FilmControl::ChooseVoices,
        Control::Tracks(_) => ffi::FilmControl::ChooseSubtitles,
        Control::Bar | Control::Play | Control::GoLive | Control::Shrink => {
            ffi::FilmControl::PlayFilm
        }
    }
}
