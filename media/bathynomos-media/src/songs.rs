//! Music, and the books that are listened to, on the drives of the player.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bathynomos_audio_core::book::{Book, Bookmark};
use bathynomos_audio_core::drive::{self, Found};
use bathynomos_audio_core::library::{Album, Kind, Library, Song};
use bathynomos_audio_core::listening::Listening;
use bathynomos_audio_core::track::Track;
use bathynomos_kit::files;
use jiff::Timestamp;
use tracing::warn;

use crate::page::Section;
use crate::source::Source;
use crate::space::{Collection, Told};
use crate::title::{Id, Picture, Title};

pub struct Songs {
    directories: Vec<PathBuf>,
    read: Mutex<Arc<Read>>,
    bookmarks: Mutex<BTreeMap<String, Bookmark>>,
    /// Where they are kept.
    kept: PathBuf,
}

/// What a title has to play.
pub enum Heard {
    /// The songs of an album, from the one in this place.
    Album(Vec<Track>, usize),
    /// A book goes on from where it was left.
    Book(Box<Listening>, Vec<Track>),
}

/// What the files told.
#[derive(Default)]
struct Read {
    /// By the identifiers of the songs; those that are none of one are known too.
    files: HashMap<String, (Found, Option<Song>)>,
    music: Library,
    books: Library,
}

impl Read {
    fn new(files: HashMap<String, (Found, Option<Song>)>) -> Self {
        let library = |kind| {
            let songs = files.values().filter_map(|(_, song)| song.as_ref());
            Library::new(songs.filter(|song| song.kind == kind).cloned())
        };
        Self {
            music: library(Kind::Music),
            books: library(Kind::Book),
            files,
        }
    }

    fn tracks(&self, album: &Album) -> Vec<Track> {
        let tracks = album.songs.iter().filter_map(|song| {
            let (found, _) = self.files.get(&song.id)?;
            Some(Track::new(song.clone(), found.clone()))
        });
        tracks.collect()
    }

    fn albums(&self) -> impl Iterator<Item = &Album> {
        self.music.albums.iter().chain(&self.books.albums)
    }
}

impl Songs {
    /// The places in the books are kept in `kept`.
    pub fn new(directories: Vec<PathBuf>, kept: &Path) -> io::Result<Self> {
        Ok(Self {
            directories,
            read: Mutex::default(),
            bookmarks: Mutex::new(files::read_undamaged(kept)?.unwrap_or_default()),
            kept: kept.to_owned(),
        })
    }

    fn read(&self) -> Arc<Read> {
        Arc::clone(&lock(&self.read))
    }

    /// `None` when the title is not one of its own, or is gone.
    pub fn heard(&self, title: &Title) -> Option<Heard> {
        let read = self.read();
        let (Id::Album(first) | Id::Audiobook(first)) = title.page() else {
            return None;
        };
        let album = read.albums().find(|album| album.id == *first)?;
        let tracks = read.tracks(album);
        if !matches!(title.page(), Id::Audiobook(_)) {
            let chosen = |track: &Track| title.id == Id::Song(track.song().id.clone());
            let first = tracks.iter().position(chosen).unwrap_or(0);
            return Some(Heard::Album(tracks, first));
        }
        let book = Book::from(album);
        let bookmark = lock(&self.bookmarks).get(first).cloned();
        let speed = bookmark.as_ref().map_or(1.0, |it| it.speed);
        let start = bookmark.map(|it| book.resume(&it.place));
        let listening = Listening::new(first.clone(), book, speed, start.unwrap_or_default());
        Some(Heard::Book(Box::new(listening), tracks))
    }

    /// Remembers where the listener is in a book, which [`Listening::id`] tells.
    pub fn keep(&self, book: String, bookmark: Bookmark) -> io::Result<()> {
        let mut bookmarks = lock(&self.bookmarks);
        bookmarks.insert(book, bookmark);
        files::keep(&self.kept, &*bookmarks)
    }

    /// The same title, with where the listener left it.
    fn left(&self, album: &Album) -> Title {
        let title = Title::from(album);
        match lock(&self.bookmarks).get(&album.id) {
            Some(bookmark) => title.left_at(&Book::from(album), &bookmark.place),
            None => title,
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` when the drive does not let it be read: it may another time.
fn open(found: &Found) -> Option<Option<Song>> {
    let song = found
        .read()
        .inspect_err(|error| warn!(%error, "a song is not read"))
        .ok()?;
    let written = found.written.and_then(|it| Timestamp::try_from(it).ok());
    Some(song.map(|song| Song {
        added: written,
        ..song
    }))
}

impl Source for Songs {
    fn collection(&self) -> Collection {
        let held: Vec<_> = self.read().albums().map(|it| self.left(it)).collect();
        let started = held.iter().filter(|it| it.reached.is_some());
        Collection {
            started: started.cloned().collect(),
            held,
        }
    }

    fn read_inside(&self) -> bool {
        let before = self.read();
        let found = self.directories.iter().flat_map(|root| drive::find(root));
        let files: HashMap<_, _> = found
            .filter_map(|found| {
                let song = match before.files.get(&found.id) {
                    Some((_, song)) => song.clone(),
                    None => open(&found)?,
                };
                Some((found.id.clone(), (found, song)))
            })
            .collect();
        let is_same = files.len() == before.files.len()
            && files.keys().all(|id| before.files.contains_key(id));
        *lock(&self.read) = Arc::new(Read::new(files));
        !is_same
    }

    fn told(&self, id: &Id) -> Option<Told> {
        let (Id::Album(first) | Id::Audiobook(first)) = id else {
            return None;
        };
        let read = self.read();
        let album = read.albums().find(|album| album.id == *first)?;
        let year = album.year.map(|year| year.to_string());
        let genre = album.songs.iter().find_map(|song| song.genre.clone());
        let facts = album.artist.clone().into_iter().chain(year).chain(genre);
        Some(Told {
            facts: facts.collect(),
            is_under_way: self.left(album).reached.is_some(),
            // One that is alone is the title itself.
            sections: match album.songs.len() {
                1 => Vec::new(),
                _ => vec![Section::from(album)],
            },
            ..Told::default()
        })
    }

    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>> {
        let (Id::Album(song) | Id::Audiobook(song) | Id::Song(song)) = id else {
            return None;
        };
        if picture != Picture::Cover {
            return None;
        }
        let read = self.read();
        let (found, _) = read.files.get(song)?;
        found
            .cover()
            .inspect_err(|error| warn!(%error, "a cover is not read"))
            .ok()?
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use bathynomos_audio_core::book::Place;

    use super::*;
    use crate::title::Medium;

    /// Two seconds of silence, which tell nothing of themselves.
    fn sound(path: &Path) -> std::io::Result<()> {
        const RATE: u32 = 8000;
        let length = 2 * RATE;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + length).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
        file.extend([RATE, RATE].map(u32::to_le_bytes).concat());
        file.extend([1_u16, 8].map(u16::to_le_bytes).concat());
        file.extend(b"data");
        file.extend(length.to_le_bytes());
        file.resize(file.len() + length as usize, 128);
        fs::write(path, file)
    }

    #[test]
    fn a_directory_of_songs_is_told_as_titles() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let album = directory.path().join("Ada Morel/Tides");
        let book = directory.path().join("Audiobooks/Jules Verne/Reef");
        for directory in [&album, &book] {
            fs::create_dir_all(directory)?;
        }
        sound(&album.join("01 Low Water.wav"))?;
        sound(&album.join("02 Harbour.wav"))?;
        sound(&book.join("01.wav"))?;
        fs::write(album.join("cover.png"), "blue")?;
        let kept = directory.path().join("state/places.json");
        let songs = Songs::new(vec![directory.path().to_owned()], &kept)?;
        assert!(songs.collection().held.is_empty());
        assert!(songs.read_inside() && !songs.read_inside());

        let held = songs.collection().held;
        let [tides, reef] = &held[..] else {
            panic!("{held:?}");
        };
        assert_eq!((&tides.name[..], &tides.by[..]), ("Tides", "Ada Morel"));
        assert_eq!(
            (&reef.name[..], reef.medium, reef.length),
            ("Reef", Medium::Books, Some(Duration::from_secs(2)))
        );
        assert_eq!(
            songs.picture(&tides.id, Picture::Cover),
            Some(b"blue".to_vec())
        );
        let told = songs.told(&tides.id);
        let parts = told.iter().flat_map(|told| &told.sections[0].entries);
        let parts: Vec<_> = parts.filter_map(|entry| entry.title()).collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (&parts[1].name[..], parts[1].length),
            ("Harbour", Some(Duration::from_secs(2)))
        );

        let Some(Heard::Album(tracks, 1)) = songs.heard(parts[1]) else {
            panic!("the second song is not the one that plays");
        };
        assert_eq!(tracks.len(), 2);
        let Some(Heard::Book(listening, _)) = songs.heard(reef) else {
            panic!("the book is not heard");
        };
        assert_eq!(listening.heard(), (0, Duration::ZERO));
        let place = Place {
            file: listening.id().to_owned(),
            at: Duration::from_secs(1),
            is_finished: false,
            heard: Timestamp::UNIX_EPOCH,
        };
        songs.keep(listening.id().to_owned(), Bookmark { place, speed: 1.5 })?;
        let songs = Songs::new(vec![directory.path().to_owned()], &kept)?;
        songs.read_inside();
        let started = songs.collection().started;
        assert_eq!(
            started.iter().map(|it| &it.id).collect::<Vec<_>>(),
            [&reef.id]
        );
        let held = songs.collection().held;

        fs::remove_dir_all(&album)?;
        assert!(songs.read_inside());
        assert_eq!(songs.collection().held, held[1..]);
        Ok(())
    }
}
