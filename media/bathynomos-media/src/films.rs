//! Films and series, on the drives of the viewer and on their servers.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_audio_core::server::Trouble;
use bathynomos_film_core::beside;
use bathynomos_film_core::decoder::Decoder;
use bathynomos_film_core::drive::{self, Drive};
use bathynomos_film_core::language::Language;
use bathynomos_film_core::library::{self, Library, Started, named};
use bathynomos_film_core::mounts::Book;
use bathynomos_film_core::owed::Owed;
use bathynomos_film_core::pictures::{self, Kind, Origin};
use bathynomos_film_core::places::{Place, PlaceOf, Places};
use bathynomos_film_core::playback::Course;
use bathynomos_film_core::source::OnServer;
use bathynomos_film_core::thumbnails::Open;
use bathynomos_film_core::tracks::{Choice, SubtitlesFile};
use bathynomos_film_core::twins;
use bathynomos_kit::covers::Covers;
use bathynomos_kit::notes::Notes;
use bathynomos_kit::remote::Remote;
use bathynomos_player::given;
use tracing::warn;

use crate::cinemas::{Cinemas, Waiting, Watched};
use crate::reader::FilmReader;
use crate::servers::{Account, Served};
use crate::source::Source;
use crate::space::{Collection, Told};
use crate::title::{Id, Picture, Title};

/// How many files of subtitles are read at once.
const AT_ONCE: usize = 2;
/// Those of a film stay in the memory while it plays, in bytes.
const MOST_SUBTITLES: u64 = 32 << 20;
/// How long files are read before what they tell is shown.
const TOLD_EVERY: Duration = Duration::from_secs(5);

pub struct Films {
    /// Other ones each time that a drive comes or goes.
    directories: Mutex<Arc<[PathBuf]>>,
    decoder: Arc<dyn Decoder>,
    /// `None` until they are looked for.
    drive: Mutex<Option<Arc<Drive>>>,
    read: Mutex<Book>,
    servers: Arc<Cinemas>,
    places: Arc<Places>,
    /// The voices and the subtitles that the viewer chose for a film or a series.
    choices: Mutex<Notes<Choice>>,
    /// Where those that are made from the films are kept.
    pictures: Option<PathBuf>,
}

/// A film, or an episode of a series, to play.
pub struct Video {
    pub title: Title,
    /// `None` when only a server has it.
    file: Option<PathBuf>,
    /// The server that has it too, which is told where the viewer is.
    server: Option<OnServer>,
    pub subtitles: Vec<SubtitlesFile>,
    /// Where the viewer left it, in seconds.
    pub start: f64,
    /// The language in which it was made, when it is known.
    pub original: Option<Language>,
    pub choice: Choice,
    pub follower: Follower,
    /// The episodes of its series, and the place of this one.
    pub episodes: Vec<Title>,
    pub current: Option<usize>,
    /// The one that follows.
    pub next: Option<Title>,
}

/// Who remembers where the viewer is in a video: what has it, one or both.
pub struct Follower {
    drive: Option<PlaceOf>,
    server: Option<Watched>,
}

impl Follower {
    pub fn keep(&mut self, position: f64) {
        if let Some(drive) = &self.drive {
            drive.keep(position);
        }
        if let Some(server) = &mut self.server {
            server.keep(position);
        }
    }

    /// The video, which lasts `length` seconds, was watched to its end.
    pub fn finish(&mut self, length: f64) {
        if let Some(drive) = &self.drive {
            drive.finish();
        }
        if let Some(server) = &mut self.server {
            server.finish(length);
        }
    }
}

/// What opens a video for the program that plays it.
#[derive(Clone)]
pub struct Reel {
    file: Option<PathBuf>,
    server: Option<OnServer>,
    subtitles: Vec<SubtitlesFile>,
}

impl Reel {
    /// What to give the program.
    pub fn open(&self) -> io::Result<File> {
        let file = self.file.as_ref().map(File::open);
        let Some(OnServer { server, id, .. }) = &self.server else {
            return file.unwrap_or_else(|| Err(io::ErrorKind::NotFound.into()));
        };
        match file {
            Some(Ok(file)) => return Ok(file),
            // The drive may be gone.
            Some(Err(error)) => warn!(%error, "a film is read from its server instead"),
            None => {}
        }
        let (server, id) = (server.clone(), id.clone());
        given::give(Remote::new(move |start, length, version| {
            Ok(server.part(&id, start, length, version)?)
        }))
    }

    /// The same for the subtitles, with the place of each among [`Video::subtitles`]: the
    /// film plays without those that are gone, or that are too many.
    pub fn open_subtitles(&self) -> Vec<(usize, File)> {
        let (next, left) = (AtomicUsize::new(0), AtomicU64::new(MOST_SUBTITLES));
        let opened = Mutex::new(Vec::new());
        let open_all = || {
            while let Some((place, file)) = {
                let place = next.fetch_add(1, Ordering::Relaxed);
                self.subtitles.get(place).map(|file| (place, file))
            } {
                match self.open_beside(&file.location, &left) {
                    Ok(file) => lock(&opened).push((place, file)),
                    Err(error) => warn!(%error, "subtitles are not read"),
                }
            }
        };
        thread::scope(|scope| {
            for _ in 1..self.subtitles.len().min(AT_ONCE) {
                // This thread reads them all without the others.
                let _ = thread::Builder::new().spawn_scoped(scope, open_all);
            }
            open_all();
        });
        let mut opened = opened.into_inner().unwrap_or_else(PoisonError::into_inner);
        opened.sort_by_key(|(place, _)| *place);
        opened
    }

    fn open_beside(&self, location: &str, left: &AtomicU64) -> io::Result<File> {
        let (None, Some(OnServer { server, .. })) = (&self.file, &self.server) else {
            return File::open(location);
        };
        let most = MOST_SUBTITLES / AT_ONCE as u64;
        let content = server.subtitles_file(location, most);
        let content = content.map_err(io::Error::other)?;
        let size = content.len() as u64;
        let has_room = left.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
            left.checked_sub(size)
        });
        has_room.map_err(|_| io::ErrorKind::FileTooLarge)?;
        given::give(io::Cursor::new(content))
    }
}

impl Video {
    pub fn reel(&self) -> Reel {
        Reel {
            file: self.file.clone(),
            server: self.server.clone(),
            subtitles: self.subtitles.clone(),
        }
    }

    /// The pictures of its seek bar: those that the server made, or else made from its file.
    pub fn thumbnails(&self, reader: &FilmReader) -> Option<Open> {
        match (&self.file, &self.server) {
            (Some(file), _) => Some(reader.thumbnails(file.clone())),
            (None, Some(it)) => Some(it.server.sheets(&it.session, &it.id)),
            (None, None) => None,
        }
    }

    /// Asks its server, if it has one, where the intro and the credits are.
    pub fn find_course(&self) -> Option<impl FnOnce() -> Option<Course> + Send + use<>> {
        let OnServer {
            server,
            session,
            id,
            ..
        } = self.server.clone()?;
        Some(move || {
            let course = server.course(&session, &id);
            course
                .inspect_err(|error| warn!(%error, "a server does not tell the parts of a film"))
                .ok()
        })
    }
}

impl Films {
    /// Where the viewer is in the films, and what was read in them, are kept in
    /// `directory`. Their pictures are in `pictures`, and in `covers` those of the servers.
    pub fn new(
        decoder: Arc<dyn Decoder>,
        directory: &Path,
        pictures: Option<PathBuf>,
        covers: Option<Arc<Covers>>,
    ) -> io::Result<Self> {
        let notes = Notes::open(directory.join("watched.json"))?;
        Ok(Self {
            directories: Mutex::default(),
            decoder,
            drive: Mutex::default(),
            read: Mutex::new(Book::open(directory.join("films.json"))),
            servers: Arc::new(Cinemas::new(
                Owed::new(
                    Notes::open(directory.join("owed-films.json"))?,
                    Notes::open(directory.join("owed-watched.json"))?,
                ),
                covers,
            )?),
            places: Arc::new(Places::new(notes)?),
            choices: Mutex::new(Notes::open(directory.join("voices.json"))?),
            pictures,
        })
    }

    /// What is known of the drives: at first, what the names of the files tell.
    fn drive(&self) -> Arc<Drive> {
        if let Some(drive) = &*lock(&self.drive) {
            return Arc::clone(drive);
        }
        let read = lock(&self.read);
        // Another thread may have looked meanwhile.
        if let Some(drive) = &*lock(&self.drive) {
            return Arc::clone(drive);
        }
        let directories = Arc::clone(&lock(&self.directories));
        let found = Arc::new(read.drive(&drive::find(&directories)));
        self.keep(&directories, Arc::clone(&found));
        found
    }

    fn are_still(&self, directories: &Arc<[PathBuf]>) -> bool {
        Arc::ptr_eq(&lock(&self.directories), directories)
    }

    /// Unless the drives are others meanwhile.
    fn keep(&self, directories: &Arc<[PathBuf]>, drive: Arc<Drive>) {
        let now = lock(&self.directories);
        if Arc::ptr_eq(&now, directories) {
            *lock(&self.drive) = Some(drive);
        }
    }

    /// What is both on a server and on a drive is there once, as the server tells it.
    fn library(&self) -> Library {
        let drive = self.drive();
        let mut drives = drive.library(|video| self.place(video));
        let on_server = self.servers.library();
        let twins = twins::find(&on_server, &drives);
        if !twins.is_empty() {
            let is_told = |video: &str, it: &Place| {
                let viewer = twins.get(video).and_then(|twin| named(twin));
                viewer.is_some_and(|(viewer, _)| it.shared_with.as_deref() == Some(viewer))
            };
            drives = drive.library(|video| self.place(video).filter(|it| !is_told(video, it)));
        }
        let mut library = on_server.clone();
        twins::unite(&mut library, drives, &on_server, twins);
        library
    }

    /// The file of a video on the drives, or of its copy there, and what the drives call it.
    fn file(&self, video: &str, library: &Library) -> Option<(String, PathBuf)> {
        let drive = self.drive();
        let copies = library.twins.iter().filter(|(_, twin)| *twin == video);
        let mut names = copies.map(|(copy, _)| copy.as_str()).chain([video]);
        names.find_map(|name| Some((name.to_owned(), drive.file(name)?.to_owned())))
    }

    /// The library, in which the episodes of this series are known.
    fn library_with(&self, series: &str) -> Library {
        let library = self.library();
        let is_on_drive = library.twins.values().any(|twin| twin == series);
        if self
            .servers
            .read_series(series, Waiting::Viewer { is_on_drive })
        {
            return self.library();
        }
        library
    }

    fn place(&self, video: &str) -> Option<Place> {
        self.places.of(video)
    }

    /// What to play of a title: itself, or the episode of a series where the viewer is.
    /// `None` when it is gone. It asks its server, if it has one.
    pub fn video(&self, title: &Title) -> Option<Video> {
        let (Id::Film(of) | Id::Series(of)) = title.page() else {
            return None;
        };
        let library = match title.page() {
            Id::Series(_) => self.library_with(of),
            _ => self.library(),
        };
        let whole = library.title(of)?;
        let videos = library.episodes(of);
        let started = match &title.id {
            Id::Episode(video) => videos.iter().find(|it| it.video == *video)?.start(of),
            _ => library.next(of)?,
        };
        let (on_drive, file) = self.file(&started.video, &library).unzip();
        let on_server = self.servers.place(&started, &library, file.is_some());
        if file.is_none() && on_server.is_none() {
            return None;
        }
        let shown = Title::from(whole);
        let current = videos.iter().position(|it| it.video == started.video);
        let next = library::episode_after(videos, &started.video);
        Some(Video {
            title: match current {
                Some(current) => shown.episode(&videos[current]),
                None => shown.clone(),
            },
            subtitles: subtitles(file.as_deref(), on_server.as_ref().map(|(it, _)| it)),
            file,
            start: on_server
                .as_ref()
                .map_or(started.position, |(_, start)| *start),
            server: on_server.as_ref().map(|(it, _)| it.clone()),
            original: whole.original_language.clone(),
            choice: lock(&self.choices).of(of).unwrap_or_default(),
            follower: self.follow(started, on_drive, on_server),
            next: next.map(|next| shown.episode(next)),
            episodes: videos.iter().map(|video| shown.episode(video)).collect(),
            current,
        })
    }

    fn follow(
        &self,
        started: Started,
        on_drive: Option<String>,
        on_server: Option<(OnServer, f64)>,
    ) -> Follower {
        Follower {
            drive: on_drive.map(|video| PlaceOf {
                places: Arc::clone(&self.places),
                video,
                length: started.length,
                shared_with: on_server.as_ref().map(|(it, _)| it.session.viewer.clone()),
            }),
            server: on_server.map(|(video, start)| self.servers.follow(video, started, start)),
        }
    }

    /// Keeps what the viewer chose for the film or the series of this title.
    pub fn choose(&self, title: &Title, choice: Choice) -> io::Result<()> {
        let (Id::Film(of) | Id::Series(of)) = title.page() else {
            return Ok(());
        };
        lock(&self.choices).keep(of, choice)
    }
}

/// Those that are in files of their own.
fn subtitles(file: Option<&Path>, on_server: Option<&OnServer>) -> Vec<SubtitlesFile> {
    let found = match (file, on_server) {
        (Some(file), _) => beside::subtitles(file),
        (None, Some(it)) => {
            let found = it.server.subtitles(&it.session, &it.id);
            found.map_err(io::Error::other)
        }
        (None, None) => Ok(Vec::new()),
    };
    found.unwrap_or_else(|error| {
        warn!(%error, "the film may lack subtitles");
        Vec::new()
    })
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Source for Films {
    fn show(&self, directories: &[PathBuf]) {
        let mut shown = lock(&self.directories);
        *shown = directories.into();
        *lock(&self.drive) = None;
    }

    fn collection(&self) -> Collection {
        let library = self.library();
        Collection {
            started: Title::watched(&library),
            held: library.titles.iter().map(Title::from).collect(),
        }
    }

    fn read_inside(&self) -> bool {
        let directories = Arc::clone(&lock(&self.directories));
        let found = drive::find(&directories);
        let mut read = lock(&self.read);
        let started = Instant::now();
        // The pages wait for it when the drives are others.
        let has_time = || Ok(self.are_still(&directories) && started.elapsed() < TOLD_EVERY);
        let is_new = read.read_new(&found, &*self.decoder, has_time);
        let is_new = is_new.unwrap_or_else(|error| {
            warn!(%error, "the films are not read");
            false
        });
        if is_new {
            self.keep(&directories, Arc::new(read.drive(&found)));
        }
        is_new
    }

    fn told(&self, id: &Id) -> Option<Told> {
        let (Id::Film(of) | Id::Series(of)) = id else {
            return None;
        };
        let library = match id {
            Id::Series(_) => self.library_with(of),
            _ => self.library(),
        };
        let title = library.title(of)?;
        let year = title.year.map(|year| year.to_string());
        let facts = year.into_iter().chain(title.genres.first().cloned());
        Some(Told {
            facts: facts.collect(),
            summary: title.synopsis.clone(),
            is_under_way: library.started.iter().any(|it| it.title == *of),
            sections: Title::from(title).seasons(library.episodes(of)),
        })
    }

    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>> {
        let (of, kinds, width) = match (id, picture) {
            (Id::Film(of) | Id::Series(of), Picture::Cover) => {
                (of, &[Kind::Poster, Kind::Backdrop][..], 480)
            }
            (Id::Film(of) | Id::Series(of), Picture::Scene) => {
                (of, &[Kind::Backdrop, Kind::Poster][..], 1920)
            }
            (Id::Film(of) | Id::Series(of), Picture::Logo) => (of, &[Kind::Logo][..], 960),
            (Id::Episode(of), Picture::Cover) => (of, &[Kind::Still][..], 480),
            _ => return None,
        };
        let drive = self.drive().gallery();
        let on_drive = |kind: &Kind| {
            let art = drive.get(&(*kind, of.clone()))?;
            let version = art.version().to_owned();
            Some((*kind, version, Origin::Disk(art.clone())))
        };
        if named(of).is_some() {
            return self.servers.picture(of, kinds, width, &*self.decoder);
        }
        let (kind, version, origin) = kinds.iter().find_map(on_drive)?;
        let picture = pictures::Picture {
            kind,
            of: of.clone(),
            version,
            width,
        };
        let kept = self.pictures.as_deref();
        if let Some(Ok(Some(file))) = kept.map(|kept| pictures::kept(&picture, kept)) {
            return Some(file);
        }
        pictures::read(&picture, &origin, kept, &*self.decoder)
            .inspect_err(|error| warn!(%error, "a picture of a film is not read"))
            .ok()
    }
}

impl Served for Films {
    fn link(&self, account: &Account) -> io::Result<()> {
        if let Account::Jellyfin(account) = account {
            self.servers.link(account);
        }
        Ok(())
    }

    fn unlink(&self, account: &Account) -> io::Result<()> {
        if let Account::Jellyfin(account) = account {
            return self.servers.unlink(account);
        }
        Ok(())
    }

    fn forget_others(&self) {
        self.servers.forget_others();
    }

    fn ask(&self, account: &Account) -> Result<bool, Trouble> {
        let Account::Jellyfin(account) = account else {
            return Ok(false);
        };
        self.servers.ask(account)
    }

    fn ask_more(&self, account: &Account) -> bool {
        let Account::Jellyfin(account) = account else {
            return false;
        };
        // Which episodes are on a drive too is known once all are.
        let on_server = self.servers.library();
        let twins = self.library().twins;
        let is_theirs =
            |series: &&str| named(series).is_some_and(|it| it.0 == account.session.viewer);
        let changed = twins::to_read(&on_server, &twins)
            .filter(is_theirs)
            .filter(|series| self.servers.read_series(series, Waiting::Nobody));
        changed.count() > 0
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs::{self, File};

    use bathynomos_film_core::decoder;
    use bathynomos_film_core::drive::{Contents, Written};
    use bathynomos_film_core::places::PlaceOf;

    use super::*;
    use crate::page::{Entry, Heading};
    use crate::title::Number;

    /// Every film lasts a hundred minutes, and is the width of its picture.
    struct Films100;

    impl Decoder for Films100 {
        fn contents(&self, _: &Path) -> io::Result<Contents> {
            Ok(Contents::Video(Written {
                length: Some(6000.0),
                ..Written::default()
            }))
        }

        fn cover(&self, _: &Path) -> Result<Vec<u8>, decoder::Error> {
            Err("there is none".into())
        }

        fn frame(&self, _: &Path, width: u32) -> Result<Vec<u8>, decoder::Error> {
            Ok([&[0xFF, 0xD8, 0xFF][..], &width.to_le_bytes()].concat())
        }
    }

    #[test]
    fn a_directory_of_films_is_told_as_titles() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("drive");
        for file in [
            "Films/Tide (2021).mkv",
            "Lighthouse/Season 1/Lighthouse S01E01.mkv",
            "Lighthouse/Season 1/Lighthouse S01E02.mkv",
            "Lighthouse/Specials/Lighthouse S00E01.mkv",
        ] {
            let file = root.join(file);
            fs::create_dir_all(file.parent().ok_or("no directory")?)?;
            File::create(file)?.set_len(1 << 20)?;
        }
        let state = directory.path().join("state");
        let pictures = directory.path().join("pictures");
        let films = Films::new(Arc::new(Films100), &state, Some(pictures), None)?;
        films.show(&[root]);

        // Their names tell them, before they are read.
        let held = films.collection().held;
        let [series, film] = &held[..] else {
            panic!("{held:?}");
        };
        assert_eq!((&series.name[..], &film.name[..]), ("Lighthouse", "Tide"));
        assert_eq!((film.length, film.pictures.scene.as_ref()), (None, None));
        assert!(films.read_inside() && !films.read_inside());
        let held = films.collection().held;
        let film = &held[1];
        assert_eq!(film.length, Some(Duration::from_secs(6000)));
        assert!(film.pictures.scene.is_some());
        let scene = films.picture(&film.id, Picture::Scene);
        assert_eq!(scene, Some(vec![0xFF, 0xD8, 0xFF, 0x80, 0x07, 0, 0]));
        assert_eq!(films.picture(&film.id, Picture::Logo), None);

        let told = films.told(&held[0].id).ok_or("it is gone")?;
        let headings: Vec<_> = told.sections.iter().map(|it| it.heading).collect();
        assert_eq!(headings, [Heading::Season(Some(1)), Heading::Season(None)]);
        let second = told.sections[0].entries[1].title().ok_or("no episode")?;
        let number = Number::Episode {
            season: Some(1),
            number: 2,
        };
        assert_eq!(second.number, Some(number));
        assert!(films.picture(&second.id, Picture::Cover).is_some());

        let Id::Episode(video) = second.id.clone() else {
            panic!("{second:?}");
        };
        let place = PlaceOf {
            places: Arc::clone(&films.places),
            video,
            length: Some(6000.0),
            shared_with: None,
        };
        place.keep(3000.0);
        let started = films.collection().started;
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].id, second.id);
        assert_eq!(started[0].reached.map(|it| it.share), Some(0.5));
        let told = films.told(&held[0].id).ok_or("it is gone")?;
        assert!(told.is_under_way);
        let entry = &told.sections[0].entries[1];
        assert!(matches!(entry, Entry::Title(it) if it.reached.is_some()));
        Ok(())
    }
}
