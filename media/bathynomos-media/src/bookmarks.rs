//! Where the listener is in the books and the episodes that are read to them.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bathynomos_audio_core::book::{Book, Bookmark};
use bathynomos_audio_core::listening::Listening;
use bathynomos_kit::files;

pub struct Bookmarks {
    file: PathBuf,
    /// By what [`Listening::id`] tells.
    all: Mutex<BTreeMap<String, Bookmark>>,
}

impl Bookmarks {
    /// They are kept in `file`.
    pub fn open(file: &Path) -> io::Result<Self> {
        Ok(Self {
            file: file.to_owned(),
            all: Mutex::new(files::read_undamaged(file)?.unwrap_or_default()),
        })
    }

    pub fn of(&self, id: &str) -> Option<Bookmark> {
        self.lock().get(id).cloned()
    }

    /// A book to read, from where it was left.
    pub(crate) fn listening(&self, id: &str, book: Book) -> Listening {
        let bookmark = self.of(id);
        let speed = bookmark.as_ref().map_or(1.0, |it| it.speed);
        let start = bookmark.map(|it| book.resume(&it.place));
        Listening::new(id.to_owned(), book, speed, start.unwrap_or_default())
    }

    pub fn keep(&self, id: String, bookmark: Bookmark) -> io::Result<()> {
        let mut all = self.lock();
        all.insert(id, bookmark);
        files::keep(&self.file, &*all)
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Bookmark>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
