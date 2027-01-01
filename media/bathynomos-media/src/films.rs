//! Films and series, on the drives of the viewer.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bathynomos_film_core::beside;
use bathynomos_film_core::decoder::Decoder;
use bathynomos_film_core::drive::{self, Drive};
use bathynomos_film_core::language::Language;
use bathynomos_film_core::library::{self, Library};
use bathynomos_film_core::mounts::Book;
use bathynomos_film_core::pictures::{self, Kind, Origin};
use bathynomos_film_core::places::{Place, PlaceOf, Places};
use bathynomos_film_core::tracks::{Choice, SubtitlesFile};
use bathynomos_kit::notes::Notes;
use tracing::warn;

use crate::source::Source;
use crate::space::{Collection, Told};
use crate::title::{Id, Picture, Title};

/// How long files are read before what they tell is shown.
const TOLD_EVERY: Duration = Duration::from_secs(5);

pub struct Films {
    directories: Vec<PathBuf>,
    decoder: Arc<dyn Decoder>,
    /// `None` until they are looked for.
    drive: Mutex<Option<Arc<Drive>>>,
    read: Mutex<Book>,
    places: Arc<Places>,
    /// The voices and the subtitles that the viewer chose for a film or a series.
    choices: Mutex<Notes<Choice>>,
    /// Where those that are made from the films are kept.
    pictures: Option<PathBuf>,
}

/// A film, or an episode of a series, to play.
pub struct Video {
    pub title: Title,
    pub file: PathBuf,
    pub subtitles: Vec<SubtitlesFile>,
    /// Where the viewer left it, in seconds.
    pub start: f64,
    /// The language in which it was made, when it is known.
    pub original: Option<Language>,
    pub choice: Choice,
    pub place: PlaceOf,
    /// The episodes of its series, and the place of this one.
    pub episodes: Vec<Title>,
    pub current: Option<usize>,
    /// The one that follows.
    pub next: Option<Title>,
}

impl Films {
    /// Where the viewer is in the films, and what was read in them, are kept in
    /// `directory`.
    pub fn new(
        directories: Vec<PathBuf>,
        decoder: Arc<dyn Decoder>,
        directory: &Path,
        pictures: Option<PathBuf>,
    ) -> io::Result<Self> {
        let notes = Notes::open(directory.join("watched.json"))?;
        Ok(Self {
            directories,
            decoder,
            drive: Mutex::default(),
            read: Mutex::new(Book::open(directory.join("films.json"))),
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
        let found = drive::find(&self.directories);
        let found = Arc::new(lock(&self.read).drive(&found));
        Arc::clone(lock(&self.drive).get_or_insert(found))
    }

    fn library(&self) -> Library {
        self.drive().library(|video| self.place(video))
    }

    fn place(&self, video: &str) -> Option<Place> {
        self.places.of(video)
    }

    /// What to play of a title: itself, or the episode of a series where the viewer is.
    /// `None` when it is not on the drives any more.
    pub fn video(&self, title: &Title) -> Option<Video> {
        let library = self.library();
        let (Id::Film(of) | Id::Series(of)) = title.page() else {
            return None;
        };
        let whole = library.title(of)?;
        let videos = library.episodes(of);
        let started = match &title.id {
            Id::Episode(video) => videos.iter().find(|it| it.video == *video)?.start(of),
            _ => library.next(of)?,
        };
        let drive = self.drive();
        let file = drive.file(&started.video)?.to_owned();
        let shown = Title::from(whole);
        let current = videos.iter().position(|it| it.video == started.video);
        let next = library::episode_after(videos, &started.video);
        Some(Video {
            title: match current {
                Some(current) => shown.episode(&videos[current]),
                None => shown.clone(),
            },
            subtitles: beside::subtitles(&file).unwrap_or_else(|error| {
                warn!(%error, "the film may lack subtitles");
                Vec::new()
            }),
            file,
            start: started.position,
            original: whole.original_language.clone(),
            choice: lock(&self.choices).of(of).unwrap_or_default(),
            place: PlaceOf {
                places: Arc::clone(&self.places),
                video: started.video,
                length: started.length,
            },
            next: next.map(|next| shown.episode(next)),
            episodes: videos.iter().map(|video| shown.episode(video)).collect(),
            current,
        })
    }

    /// Keeps what the viewer chose for the film or the series of this title.
    pub fn choose(&self, title: &Title, choice: Choice) -> io::Result<()> {
        let (Id::Film(of) | Id::Series(of)) = title.page() else {
            return Ok(());
        };
        lock(&self.choices).keep(of, choice)
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Source for Films {
    fn collection(&self) -> Collection {
        let library = self.library();
        Collection {
            started: Title::watched(&library),
            held: library.titles.iter().map(Title::from).collect(),
        }
    }

    fn read_inside(&self) -> bool {
        let started = Instant::now();
        let found = drive::find(&self.directories);
        let mut read = lock(&self.read);
        let has_time = || Ok(started.elapsed() < TOLD_EVERY);
        let is_new = read.read_new(&found, &*self.decoder, has_time);
        let is_new = is_new.unwrap_or_else(|error| {
            warn!(%error, "the films are not read");
            false
        });
        if is_new {
            *lock(&self.drive) = Some(Arc::new(read.drive(&found)));
        }
        is_new
    }

    fn told(&self, id: &Id) -> Option<Told> {
        let (Id::Film(of) | Id::Series(of)) = id else {
            return None;
        };
        let library = self.library();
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
        let gallery = self.drive().gallery();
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
        let (kind, art) = kinds
            .iter()
            .find_map(|kind| Some((*kind, gallery.get(&(*kind, of.clone()))?)))?;
        let picture = pictures::Picture {
            kind,
            of: of.clone(),
            version: art.version().to_owned(),
            width,
        };
        let kept = self.pictures.as_deref();
        if let Some(Ok(Some(file))) = kept.map(|kept| pictures::kept(&picture, kept)) {
            return Some(file);
        }
        pictures::read(&picture, &Origin::Disk(art.clone()), kept, &*self.decoder)
            .inspect_err(|error| warn!(%error, "a picture of a film is not read"))
            .ok()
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
        let films = Films::new(vec![root], Arc::new(Films100), &state, Some(pictures))?;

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
