//! The books of a directory that the owner of the machine names, which is only read
//! ([ADR 0106](../../../docs/adr/0106-the-app-of-the-home-service-and-its-books.md)).
//!
//! A look finds the files and has a confined process read what each tells about itself. Only
//! what changed is read again. As with games, a file is left alone until it has stayed the same
//! for a while. Books are then named: each keeps its id when its file is moved, renamed or
//! completed.

mod covers;
mod kept;
mod naming;
#[cfg(test)]
mod tests;
mod told;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, DirEntry, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bathynomos_book_files::{
    About, Item, Series, Source, Task, Unread, arrange, is_book, is_sheet, sheets_of,
};
use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_save::Digest;
use tracing::{debug, error, info, warn};

pub use self::covers::{Covers, ReadCover};
use crate::database::Database;
use crate::named::{self, LOOK_EVERY, READ_FOR, SETTLED_AFTER, Stamp};

/// How deep directories are followed.
const DEEPEST: usize = 16;

/// What of a file names a book: its size, its first bytes and its last. EPUB and CBZ end with
/// the list of all they hold and its checksums.
const FIRST: u64 = 64 << 10;
const LAST: u64 = 256 << 10;

/// How many looks in a row a file or a directory cannot be read before the others stop waiting
/// for it: it may never be, as without the right to.
const TRIES: u32 = 3;

/// How many books are kept at once.
const KEPT_TOGETHER: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read the directory of books: {0}")]
    Directory(#[source] io::Error),
    #[error("cannot run the program that reads books: {0}")]
    Reader(#[source] io::Error),
    #[error("cannot list the books: {0}")]
    Told(#[source] io::Error),
    #[error("cannot keep what books tell: {0}")]
    Database(#[from] rusqlite::Error),
}

/// A book of the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// The digest that it had when it was first seen.
    pub id: Digest,
    /// Several when it has copies.
    pub files: Vec<BookFile>,
    pub about: About,
}

/// A file of a book, as the last look found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookFile {
    /// Below the directory.
    pub path: PathBuf,
    pub(crate) digest: Digest,
    pub(crate) stamp: Stamp,
}

/// The books as the last look found them.
#[derive(Debug, Clone, Default)]
pub struct List {
    pub books: Arc<Vec<Book>>,
    /// The series that they make.
    pub series: Arc<Vec<Series>>,
    /// Another one when anything that is told of a book changes; `None` before the first look.
    pub version: Option<Digest>,
    /// Why no book can be read on this system.
    pub refused: Option<Unread>,
}

/// Has a file read by a process that can do nothing else. The outer error is that of a program
/// that cannot run.
pub type ReadBook =
    Box<dyn Fn(Task, File, &Interrupt) -> io::Result<Result<About, Unread>> + Send + Sync>;

/// The directory. One thread looks while others read the list.
pub struct Books {
    directory: PathBuf,
    read_book: ReadBook,
    database: Database,
    covers: Covers,
    list: Mutex<List>,
    /// Held for the whole of a look.
    looked: Mutex<Looked>,
}

/// What is known of a file, that of a book or the sheet of one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Known {
    stamp: Stamp,
    /// That of its ends, and of its size.
    digest: Digest,
    /// `None` when it is no book nor sheet that can be read.
    about: Option<About>,
    /// The id of the book: a digest that it had once.
    book: Option<Digest>,
    /// Whether `book` was decided for this content, none for a sheet. Else it is the one that
    /// was there before.
    is_named: bool,
}

/// What is remembered from one look to the next.
#[derive(Default)]
struct Looked {
    /// The files that changed, as they are and since when.
    changed: HashMap<PathBuf, (Stamp, Instant)>,
    /// How many times in a row a file or a directory could not be read.
    failures: HashMap<PathBuf, u32>,
}

/// The files of the directory.
struct Found {
    /// By their paths below it.
    files: BTreeMap<PathBuf, Stamp>,
    /// What could not be read.
    failed: Vec<PathBuf>,
}

impl Books {
    /// The books of `directory`, none before the first look.
    pub fn new(directory: &Path, read_book: ReadBook, database: Database, covers: Covers) -> Self {
        Self {
            directory: directory.to_owned(),
            read_book,
            database,
            covers,
            list: Mutex::default(),
            looked: Mutex::default(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn list(&self) -> List {
        lock(&self.list).clone()
    }

    /// Looks at what the directory holds, and tells how long to wait before the next look.
    /// `None` when `interrupt` was set. The list stays as it was then, and when the directory
    /// cannot be read.
    pub fn look(&self, interrupt: &Interrupt) -> Result<Option<Duration>, Error> {
        self.look_at(Instant::now(), READ_FOR, interrupt)
    }

    fn look_at(
        &self,
        now: Instant,
        read_for: Duration,
        interrupt: &Interrupt,
    ) -> Result<Option<Duration>, Error> {
        let looked = &mut *lock(&self.looked);
        let changed = &mut looked.changed;
        let Found { files, mut failed } = self.files()?;
        let until = Instant::now() + read_for;
        let mut next = LOOK_EVERY;
        let mut refused = None;
        let mut before = kept::files(&self.database.lock())?;
        let mut present = BTreeMap::new();
        let mut read = Vec::new();
        let mut unread = Vec::new();
        for (path, stamp) in &files {
            let known = before.remove(path);
            let book = known.as_ref().and_then(|known| known.book);
            let is_known = known.as_ref().is_some_and(|known| known.stamp == *stamp);
            // Until it is read again, it is what it was.
            present.extend(known.map(|known| (path.clone(), known)));
            if is_known {
                continue;
            }
            unread.push(path);
            if refused.is_some() {
                continue;
            }
            let (as_it_is, since) = *changed.entry(path.clone()).or_insert((*stamp, now));
            if as_it_is != *stamp {
                changed.insert(path.clone(), (*stamp, now));
            }
            if as_it_is != *stamp || now.duration_since(since) < SETTLED_AFTER {
                next = next.min(SETTLED_AFTER);
                continue;
            }
            if interrupt.get().is_some() {
                return Ok(None);
            }
            if Instant::now() >= until {
                next = Duration::ZERO;
                continue;
            }
            let (digest, about) = match self.read(path, stamp, interrupt)? {
                Ok(read) => read,
                Err(Unread::NotConfined) => {
                    refused = Some(Unread::NotConfined);
                    continue;
                }
                Err(_) if interrupt.get().is_some() => return Ok(None),
                Err(_) => {
                    failed.push(path.clone());
                    unread.pop();
                    continue;
                }
            };
            unread.pop();
            changed.remove(path);
            let known = Known {
                stamp: *stamp,
                digest,
                about,
                book,
                is_named: is_sheet(path),
            };
            read.push((path.clone(), known));
            if read.len() >= KEPT_TOGETHER {
                self.keep(&mut read, &mut present)?;
            }
        }
        self.keep(&mut read, &mut present)?;
        changed.retain(|path, _| files.contains_key(path));
        let tries = failed.into_iter().map(|path| {
            let before = looked.failures.get(&path).copied().unwrap_or(0);
            (path, before + 1)
        });
        looked.failures = tries.collect();
        let failures = looked.failures.iter();
        unread.extend(failures.filter_map(|(path, tries)| (*tries < TRIES).then_some(path)));
        // They say nothing of which books the files are.
        unread.retain(|path| !is_sheet(path));
        let unread = naming::Left {
            any: !unread.is_empty(),
            of_known: unread.iter().any(|path| present.contains_key(*path)),
        };
        naming::follow_moved(&mut present, &before);
        self.name(&mut present, unread)?;
        if !unread.any {
            self.forget_moved(before, &present)?;
        }
        self.show(present, refused)?;
        Ok(Some(next))
    }

    /// Keeps the files that were read, and empties `read`.
    fn keep(
        &self,
        read: &mut Vec<(PathBuf, Known)>,
        present: &mut BTreeMap<PathBuf, Known>,
    ) -> Result<(), Error> {
        kept::keep(&mut self.database.lock(), read)?;
        present.extend(read.drain(..));
        Ok(())
    }

    /// Decides which books the files are, as far as what is `unread` lets it.
    fn name(
        &self,
        present: &mut BTreeMap<PathBuf, Known>,
        unread: naming::Left,
    ) -> Result<(), Error> {
        let books = {
            let db = self.database.lock();
            let mut books = HashMap::new();
            for known in present.values().filter(|known| known.is_to_name()) {
                if let Some(book) = kept::book(&db, &known.digest)? {
                    books.insert(known.digest, book);
                }
            }
            books
        };
        let named = naming::name(present, &books, unread);
        for named in named.chunks(KEPT_TOGETHER) {
            kept::name(&mut self.database.lock(), named)?;
        }
        for (path, _, book) in named {
            if let Some(known) = present.get_mut(&path) {
                known.book = Some(book);
                known.is_named = true;
            }
        }
        Ok(())
    }

    /// Forgets the files that are `gone` and whose content is elsewhere now. The others stay
    /// known: a share that is not mounted looks like an empty directory. The sheets that were
    /// beside go with them, as Calibre writes them again when it moves a book.
    fn forget_moved(
        &self,
        gone: HashMap<PathBuf, Known>,
        present: &BTreeMap<PathBuf, Known>,
    ) -> Result<(), Error> {
        let contents: HashSet<Digest> = present.values().map(|known| known.digest).collect();
        let moved = gone
            .iter()
            .filter(|(_, known)| contents.contains(&known.digest));
        let moved = moved.flat_map(|(path, _)| {
            let sheets = sheets_of(path, true).filter(|sheet| gone.contains_key(sheet));
            sheets.chain([path.clone()])
        });
        let moved: Vec<PathBuf> = moved.collect();
        Ok(kept::forget(&mut self.database.lock(), &moved)?)
    }

    /// Puts what the look found in the place of the list.
    fn show(
        &self,
        present: BTreeMap<PathBuf, Known>,
        refused: Option<Unread>,
    ) -> Result<(), Error> {
        let mut books: Vec<Book> = Vec::new();
        let mut places = HashMap::new();
        let titles = titles(present.keys());
        for (path, known) in &present {
            if is_sheet(path) {
                continue;
            }
            let Some(about) = known.about.clone() else {
                continue;
            };
            // One whose book is not decided is shown apart.
            let id = known.book.filter(|_| known.is_named);
            let id = id.unwrap_or(known.digest);
            let place = *places.entry(id).or_insert(books.len());
            let file = BookFile {
                path: path.clone(),
                digest: known.digest,
                stamp: known.stamp,
            };
            match books.get_mut(place) {
                Some(book) => book.files.push(file),
                None => books.push(Book {
                    id,
                    files: vec![file],
                    about,
                }),
            }
        }
        let mut sources = vec![Source::Book; books.len()];
        for (book, source) in books.iter_mut().zip(&mut sources) {
            let mut sheets = book
                .files
                .iter()
                .flat_map(|file| sheets(&file.path, &titles));
            if let Some(sheet) = sheets.find_map(|sheet| present.get(&sheet)?.about.as_ref()) {
                book.about = book.about.clone().with(sheet);
                if !sheet.series.is_empty() {
                    *source = Source::Sheet;
                }
            }
        }
        let items = books.iter().zip(&sources).map(|(book, source)| Item {
            path: (book.files.first()).map_or(Path::new(""), |file| &file.path),
            about: &book.about,
            source: *source,
        });
        let series = arrange(items);
        let version = told::version(&books, &series).map_err(Error::Told)?;
        let mut list = lock(&self.list);
        if refused.is_some() && list.refused.is_none() {
            error!("no book can be read: the system does not let a program give up its rights");
        }
        if list.books.len() != books.len() {
            info!(books = books.len(), "the directory of books changed");
        }
        let is_new = list.version != Some(version);
        *list = List {
            books: Arc::new(books),
            series: Arc::new(series),
            version: Some(version),
            refused,
        };
        drop(list);
        if is_new {
            let files = kept::digests(&self.database.lock())?;
            self.covers.retain(&files);
        }
        Ok(())
    }

    /// The files that may be books.
    fn files(&self) -> Result<Found, Error> {
        let mut files = BTreeMap::new();
        let mut others = BTreeMap::new();
        let mut failed = Vec::new();
        let mut directories = vec![(PathBuf::new(), 0)];
        while let Some((directory, depth)) = directories.pop() {
            let path = self.directory.join(&directory);
            let entries: Vec<DirEntry> =
                match fs::read_dir(&path).and_then(|entries| entries.collect()) {
                    Ok(entries) => entries,
                    Err(error) if depth == 0 => return Err(Error::Directory(error)),
                    Err(error) => {
                        warn!(?path, %error, "cannot read a directory of books");
                        failed.push(directory);
                        continue;
                    }
                };
            for entry in entries {
                let name = entry.file_name();
                let path = directory.join(&name);
                // A link is neither a file nor a directory, so nothing outside is read.
                let metadata = match entry.metadata() {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => {
                        warn!(?path, %error, "cannot read a file of the books");
                        failed.push(path);
                        continue;
                    }
                };
                let name = name.to_string_lossy();
                if metadata.is_dir() && depth < DEEPEST && !is_of_the_system(&name) {
                    directories.push((path, depth + 1));
                    continue;
                }
                if !metadata.is_file() || name.starts_with('.') {
                    continue;
                }
                if is_book(&path) {
                    files.insert(path, Stamp::of(&metadata));
                } else if is_sheet(&path) {
                    others.insert(path, Stamp::of(&metadata));
                }
            }
        }
        let titles = titles(files.keys());
        let sheets = files.keys().flat_map(|book| sheets(book, &titles));
        let sheets: Vec<_> = sheets
            .filter_map(|path| others.remove_entry(&path))
            .collect();
        files.extend(sheets);
        Ok(Found { files, failed })
    }

    /// The digest of the file at `path` and what it tells about itself, if it is as `stamp`
    /// says. An error is that of a file to read another time.
    fn read(
        &self,
        path: &Path,
        stamp: &Stamp,
        interrupt: &Interrupt,
    ) -> Result<Result<(Digest, Option<About>), Unread>, Error> {
        let unreadable = |error: io::Error| {
            warn!(path = ?path, %error, "cannot read a file of the books");
            Ok(Err(Unread::Unreadable))
        };
        let opened = named::open(&self.directory, path).and_then(|mut file| {
            let digest = digest(&mut file, stamp.size)?;
            file.rewind()?;
            Ok((digest, file.try_clone()?, file))
        });
        let (digest, given, file) = match opened {
            Ok(opened) => opened,
            Err(error) => return unreadable(error),
        };
        let task = if is_sheet(path) {
            Task::Sheet
        } else {
            Task::Book
        };
        let about = (self.read_book)(task, given, interrupt).map_err(Error::Reader)?;
        match file.metadata() {
            Ok(after) if Stamp::of(&after) == *stamp => {}
            Ok(_) => return Ok(Err(Unread::Unreadable)),
            Err(error) => return unreadable(error),
        }
        Ok(match about {
            Ok(about) => Ok((digest, Some(about))),
            Err(why @ (Unread::Unreadable | Unread::NotConfined)) => {
                debug!(path = ?path, %why, "a book is left for later");
                Err(why)
            }
            Err(why) => {
                warn!(path = ?path, %why, "a file tells nothing about a book");
                Ok((digest, None))
            }
        })
    }
}

/// The books that each directory has, without their extensions: Calibre keeps the formats of one
/// side by side.
fn titles<'a>(files: impl Iterator<Item = &'a PathBuf>) -> HashMap<PathBuf, HashSet<PathBuf>> {
    let mut titles: HashMap<PathBuf, HashSet<PathBuf>> = HashMap::new();
    for file in files.filter(|file| is_book(file)) {
        let directory = file.parent().unwrap_or(file).to_owned();
        let of_directory = titles.entry(directory).or_default();
        of_directory.insert(file.with_extension(""));
    }
    titles
}

/// Where the sheet of this book may be.
fn sheets(
    book: &Path,
    titles: &HashMap<PathBuf, HashSet<PathBuf>>,
) -> impl Iterator<Item = PathBuf> {
    let beside = book.parent().and_then(|directory| titles.get(directory));
    sheets_of(book, beside.is_some_and(|titles| titles.len() == 1))
}

/// Whether a system keeps this directory beside those of the user.
fn is_of_the_system(name: &str) -> bool {
    name.starts_with(['.', '@', '#', '$']) || ["__MACOSX", "lost+found"].contains(&name)
}

/// The digest that names a book.
fn digest(file: &mut File, size: u64) -> io::Result<Digest> {
    let mut parts = size.to_le_bytes().to_vec();
    file.by_ref().take(FIRST).read_to_end(&mut parts)?;
    let last = size.saturating_sub(LAST).max(FIRST);
    file.seek(SeekFrom::Start(last))?;
    file.by_ref().take(LAST).read_to_end(&mut parts)?;
    Ok(Digest::of(&parts))
}

/// Panics abort the process, so a lock is never poisoned in practice.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
