//! The films and the series of the servers.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use bathynomos_audio_core::server::Trouble;
use bathynomos_film_core::decoder::Decoder;
use bathynomos_film_core::jellyfin::{self, Server, Session};
use bathynomos_film_core::library::{self, EpisodeVideo, Library, Started, named};
use bathynomos_film_core::owed::{Debt, Mark, Owed};
use bathynomos_film_core::pictures::{self, Origin};
use bathynomos_film_core::places::Place;
use bathynomos_film_core::source::{self, Left, Memory, OnServer};
use bathynomos_kit::covers::{AccountCovers, Covers};
use bathynomos_kit::jellyfin::Account;
use bathynomos_kit::worker::Worker;
use jiff::Timestamp;
use tracing::warn;

/// What the viewer waits for is given up after this, when it can be done without.
const PATIENCE: Duration = Duration::from_secs(3);
/// A server that did not answer is not waited for again so soon.
const AWAY_FOR: Duration = Duration::from_secs(60);
/// How many times something is read while the viewer moves.
const TRIES: usize = 3;

/// What an account may watch. Its titles and its videos are [`named`] in the scope of its
/// viewer.
struct Cinema {
    server: Server,
    /// The same, which is not waited for long.
    quick: Server,
    session: Session,
    covers: Option<Arc<AccountCovers>>,
    library: Library,
    /// Counts the videos that the viewer left: what was read before is out of date.
    turn: u64,
    /// When it last did not answer.
    away: Option<Instant>,
}

impl Cinema {
    fn is_away(&self) -> bool {
        self.away.is_some_and(|away| away.elapsed() < AWAY_FOR)
    }
}

/// Who waits for an answer.
#[derive(Clone, Copy)]
pub enum Waiting {
    Nobody,
    /// They do without it if what they want is on a drive too.
    Viewer {
        is_on_drive: bool,
    },
}

/// Its calls that ask a server block.
pub struct Cinemas {
    /// By viewer.
    all: Mutex<BTreeMap<String, Cinema>>,
    covers: Option<Arc<Covers>>,
    /// What the servers do not know yet.
    owed: Arc<Owed>,
    /// Tells them where the viewer is.
    teller: Arc<Worker>,
    /// Writes where the viewer is, away from the view.
    keeper: Worker,
}

impl Cinemas {
    pub fn new(owed: Owed, covers: Option<Arc<Covers>>) -> io::Result<Self> {
        Ok(Self {
            all: Mutex::default(),
            covers,
            owed: Arc::new(owed),
            teller: Arc::new(Worker::new("telling")?),
            keeper: Worker::new("watching")?,
        })
    }

    pub fn link(&self, account: &Account) {
        let session = account.session.clone();
        let server = Server::of(account);
        let mut all = lock(&self.all);
        let before = all.remove(&session.viewer);
        let cinema = Cinema {
            quick: server.within(PATIENCE),
            server,
            covers: self.covers.as_ref().map(|it| it.of(&session.viewer)),
            library: before.map(|it| it.library).unwrap_or_default(),
            turn: 0,
            away: None,
            session,
        };
        all.insert(cinema.session.viewer.clone(), cinema);
    }

    pub fn unlink(&self, account: &Account) -> io::Result<()> {
        let session = &account.session;
        lock(&self.all).remove(&session.viewer);
        self.settle();
        // After all that it is being told.
        let (owed, theirs) = (Arc::clone(&self.owed), session.clone());
        self.teller.run(move || owed.forget(&theirs));
        let covers = self.covers.as_ref();
        covers.map_or(Ok(()), |covers| covers.remove(&session.viewer))
    }

    pub fn forget_others(&self) {
        let viewers: Vec<_> = lock(&self.all).keys().cloned().collect();
        let viewers: Vec<_> = viewers.iter().map(String::as_str).collect();
        let covers = self.covers.as_ref();
        if let Some(Err(error)) = covers.map(|covers| covers.remove_others(&viewers)) {
            warn!(%error, "pictures that nobody can see are left on this device");
        }
    }

    /// What all of them have, as far as is known.
    pub fn library(&self) -> Library {
        let mut whole = Library::default();
        for cinema in lock(&self.all).values() {
            whole.join(cinema.library.clone());
            whole.marks.extend(cinema.library.marks.clone());
        }
        whole
    }

    /// Looks at who has this title or this video, and what it is called there.
    fn with<'a, T>(&self, name: &'a str, look: impl FnOnce(&Cinema, &'a str) -> T) -> Option<T> {
        let (viewer, name) = named(name)?;
        Some(look(lock(&self.all).get(viewer)?, name))
    }

    /// Changes what is known of this viewer, unless they are gone, or signed in again.
    fn change<T>(&self, session: &Session, change: impl FnOnce(&mut Cinema) -> T) -> Option<T> {
        let mut all = lock(&self.all);
        let cinema = all.get_mut(&session.viewer);
        Some(change(cinema.filter(|it| it.session == *session)?))
    }

    /// Notes whether a server answered.
    fn hear<T>(&self, session: &Session, answer: &jellyfin::Result<T>) {
        let is_away = answer.as_ref().is_err_and(jellyfin::Error::is_absence);
        self.change(session, |cinema| {
            cinema.away = is_away.then(Instant::now);
        });
    }

    /// Waits until the places that the viewer has just left are written.
    fn settle(&self) {
        let (done, is_done) = mpsc::channel::<()>();
        self.keeper.run(move || drop(done));
        // It ends without a message.
        let _ = is_done.recv();
    }

    /// Reads this until the viewer leaves no video meanwhile, then changes what is known with
    /// it.
    fn read<T, E>(
        &self,
        session: &Session,
        read: impl Fn() -> Result<T, E>,
        change: impl FnOnce(&mut Library, T) -> bool,
    ) -> Result<bool, E> {
        for _ in 0..TRIES {
            let Some(turn) = self.change(session, |cinema| cinema.turn) else {
                break;
            };
            self.settle();
            let found = read()?;
            let mut all = lock(&self.all);
            let cinema = all.get_mut(&session.viewer);
            let cinema = cinema.filter(|it| it.session == *session && it.turn == turn);
            if let Some(cinema) = cinema {
                return Ok(change(&mut cinema.library, found));
            }
        }
        Ok(false)
    }

    /// Reads again what this account may watch. Whether it changed.
    pub fn ask(&self, account: &Account) -> Result<bool, Trouble> {
        let (server, session) = (Server::of(account), &account.session);
        let read = || {
            self.owed.tell(&server, session);
            let library = server.library(session);
            self.hear(session, &library);
            Ok(library?.scoped(&session.viewer))
        };
        let has_changed = self.read(session, read, |known, mut library| {
            library.fill_from(known.clone());
            let has_changed = *known != library;
            *known = library;
            has_changed
        });
        has_changed.map_err(|error: jellyfin::Error| Trouble::from(&error))
    }

    /// Reads again the episodes of a series, if it is on a server, and where the viewer is
    /// in them. Whether something changed.
    pub fn read_series(&self, series: &str, waiting: Waiting) -> bool {
        let found = self.with(series, |cinema, name| {
            let is_known = cinema.library.episodes.contains_key(series);
            let server = match waiting {
                Waiting::Viewer { is_on_drive: true } | Waiting::Nobody if cinema.is_away() => {
                    return None;
                }
                Waiting::Viewer { is_on_drive } if is_on_drive || is_known => &cinema.quick,
                // The first time may take long.
                Waiting::Viewer { .. } | Waiting::Nobody => &cinema.server,
            };
            Some((server.clone(), cinema.session.clone(), name))
        });
        let Some((server, session, name)) = found.flatten() else {
            return false;
        };
        let read = || {
            // Before the server is asked, which may be told meanwhile.
            let owed = self.owed.places(&session);
            let episodes = server.episodes(&session, name);
            self.hear(&session, &episodes);
            let episodes = episodes?.into_iter();
            let episodes = episodes.map(|episode| {
                let mark = Mark::new(episode.position, episode.watched);
                let place = owed.get(&episode.video).and_then(|it| left_here(it, mark));
                left_at(episode, place, &session.viewer)
            });
            Ok(episodes.collect::<Vec<_>>())
        };
        let has_changed = self.read(&session, read, |library, episodes| {
            let started = library.started.clone();
            go_on(library, series, library::go_on(series, &episodes));
            let is_same = library.episodes.get(series) == Some(&episodes);
            library.learn(series.to_owned(), episodes);
            !is_same || library.started != started
        });
        has_changed.unwrap_or_else(|error: jellyfin::Error| {
            warn!(%error, "the episodes of a series are not read");
            false
        })
    }

    /// Where the viewer is in a video of the library, which its server may have from
    /// elsewhere since. `None` for one that no server has.
    pub fn place(
        &self,
        started: &Started,
        library: &Library,
        is_on_drive: bool,
    ) -> Option<(OnServer, f64)> {
        let (server, quick, session, id) = self.with(&started.video, |cinema, id| {
            let quick = (!(is_on_drive && cinema.is_away())).then(|| cinema.quick.clone());
            (cinema.server.clone(), quick, cinema.session.clone(), id)
        })?;
        self.settle();
        let owed = self.owed.places(&session).remove(id);
        let known = library.marks.get(&started.video).copied();
        let told = quick.and_then(|quick| {
            let mark = quick.mark(&session, id);
            self.hear(&session, &mark);
            mark.inspect_err(|error| warn!(%error, "a server does not tell where a film was left"))
                .ok()
        });
        let mark = told.unwrap_or(known);
        let start = match owed.as_ref().and_then(|owed| left_here(owed, mark)) {
            Some(place) => place.position,
            None if mark == known => started.position,
            None => match mark {
                Some(Mark::At(milliseconds)) => milliseconds as f64 / 1000.0,
                Some(Mark::Watched) | None => 0.0,
            },
        };
        // What was watched to its end is told all the same.
        let is_apart = |owed: &Debt| !owed.is_last(mark.as_ref()) && !owed.place.watched;
        let video = OnServer {
            id: id.to_owned(),
            server,
            session,
            length: started.length,
            owed: Some(Arc::clone(&self.owed)),
            mark,
            // Of the two places, this one is now that of the viewer.
            is_chosen: told.is_some() && owed.as_ref().is_some_and(is_apart),
        };
        Some((video, start))
    }

    /// Tells the server from now on where the viewer is in this video, which starts at
    /// `start`.
    pub fn follow(self: &Arc<Self>, video: OnServer, started: Started, start: f64) -> Watched {
        let session = video.session.clone();
        let memory = source::follow(video, start, Arc::clone(&self.teller));
        Watched {
            cinemas: Arc::clone(self),
            session,
            started: Some(started),
            left: Left::Unplayed,
            memory: Some(Arc::new(Mutex::new(memory))),
        }
    }

    /// The library has the place before the server tells it.
    fn leave(&self, session: &Session, started: Started, left: Left) {
        let place = match left {
            Left::Unplayed => return,
            Left::At(position) => Place::left_at(position, started.length),
            Left::AtTheEnd => Place::at_the_end(),
        };
        let played = Started {
            date: Some(place.date),
            ..started
        };
        self.change(session, |cinema| {
            cinema.turn += 1;
            let library = &mut cinema.library;
            match Mark::new(place.position, place.watched) {
                Some(mark) => library.marks.insert(played.video.clone(), mark),
                None => library.marks.remove(&played.video),
            };
            if place.watched || place.position > 0.0 {
                library.leave(played, (!place.watched).then_some(place.position));
                return;
            }
            // The viewer had only a look, or went back to the start.
            let mut under_way = library.started.iter();
            let under_way = under_way.position(|it| it.title == played.title);
            match under_way {
                Some(_) if played.episode.is_some() => library.leave(played, Some(0.0)),
                Some(place) => drop(library.started.remove(place)),
                None => {}
            }
        });
    }

    /// The first picture that there is of these kinds, of a title or of an episode, which is
    /// then kept.
    pub fn picture(
        &self,
        of: &str,
        kinds: &[pictures::Kind],
        width: u32,
        decoder: &dyn Decoder,
    ) -> Option<Vec<u8>> {
        let found = self.with(of, |cinema, name| {
            let mut kinds = kinds.iter();
            let (kind, version) =
                kinds.find_map(|kind| Some((*kind, version(&cinema.library, of, *kind)?)))?;
            let picture = pictures::Picture {
                kind,
                of: name.to_owned(),
                version,
                width,
            };
            Some((cinema.server.clone(), cinema.covers.clone(), picture))
        });
        let (server, covers, picture) = found??;
        let name = picture.to_string();
        if let Some(kept) = covers.as_ref().and_then(|covers| covers.kept(&name)) {
            return Some(kept);
        }
        let read = pictures::read(&picture, &Origin::Server(server), None, decoder);
        let read = read
            .inspect_err(|error| warn!(%error, "a picture of a film is not read"))
            .ok()?;
        if let Some(covers) = covers {
            covers.put(&name, &read);
        }
        Some(read)
    }
}

/// Follows the viewer in a video until it is dropped. Nothing in it waits for the disk nor
/// for the server.
pub struct Watched {
    cinemas: Arc<Cinemas>,
    session: Session,
    /// `None` once it is left.
    started: Option<Started>,
    left: Left,
    /// The same.
    memory: Option<Arc<Mutex<dyn Memory + Send>>>,
}

impl Watched {
    pub fn keep(&mut self, position: f64) {
        // The view may still be on the last picture.
        if self.left != Left::AtTheEnd {
            self.left = Left::At(position);
        }
        self.remember(move |memory| memory.keep(position));
    }

    /// The video, which lasts `length` seconds, was watched to its end.
    pub fn finish(&mut self, length: f64) {
        self.left = Left::AtTheEnd;
        self.remember(move |memory| memory.finish(length));
    }

    fn remember(&self, act: impl FnOnce(&mut (dyn Memory + Send)) + Send + 'static) {
        if let Some(memory) = self.memory.clone() {
            self.cinemas.keeper.run(move || act(&mut *lock(&memory)));
        }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        // The last to hold it writes where the viewer was.
        let memory = self.memory.take();
        self.cinemas.keeper.run(move || drop(memory));
        if let Some(started) = self.started.take() {
            self.cinemas.leave(&self.session, started, self.left);
        }
    }
}

/// The place that the server does not know, unless its own, which has this mark, is what the
/// viewer goes on from: one that they reached elsewhere since, and further.
fn left_here(owed: &Debt, mark: Option<Mark>) -> Option<Place> {
    let is_further = match mark {
        Some(Mark::At(milliseconds)) => owed.place.position * 1000.0 > milliseconds as f64,
        Some(Mark::Watched) | None => false,
    };
    (owed.is_last(mark.as_ref()) || is_further).then(|| owed.place.clone())
}

/// An episode as the library has it, at this place if it is not that of the server.
fn left_at(episode: EpisodeVideo, place: Option<Place>, viewer: &str) -> EpisodeVideo {
    let video = format!("{viewer}/{}", episode.video);
    match place {
        Some(place) => EpisodeVideo {
            video,
            position: place.position,
            watched: place.watched,
            date: Some(place.date),
            ..episode
        },
        None => EpisodeVideo { video, ..episode },
    }
}

/// That of a picture of this title, or of this episode.
fn version(library: &Library, of: &str, kind: pictures::Kind) -> Option<String> {
    if kind == pictures::Kind::Still {
        let mut episodes = library.episodes.values().flatten();
        let still = episodes.find(|it| it.video == of).map(|it| &it.episode);
        // One to go on with, whose series was not opened.
        let started = || library.started.iter().find(|it| it.video == of);
        let still = still.or_else(|| started()?.episode.as_ref());
        return still?.still.clone();
    }
    let pictures = &library.title(of)?.pictures;
    match kind {
        pictures::Kind::Poster => pictures.poster.clone(),
        pictures::Kind::Backdrop => pictures.backdrop.clone(),
        pictures::Kind::Logo => pictures.logo.clone(),
        _ => None,
    }
}

/// What the episodes of a series tell to go on with takes the place of what was known
/// before, unless that is newer.
fn go_on(library: &mut Library, series: &str, found: Option<(Timestamp, Option<Started>)>) {
    let known = library.started.iter().position(|it| it.title == series);
    let Some((date, next)) = found else {
        return;
    };
    if known.is_some_and(|known| library.started[known].date > Some(date)) {
        return;
    }
    if let Some(known) = known {
        library.started.remove(known);
    }
    library.started.extend(next);
    library
        .started
        .sort_by_key(|started| std::cmp::Reverse(started.date));
}

fn lock<T: ?Sized>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
