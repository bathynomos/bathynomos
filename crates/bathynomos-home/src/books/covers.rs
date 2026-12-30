//! The covers of the books, made small when they are first asked for. Losing one costs nothing but
//! making it again.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bathynomos_book_files::Unread;
use bathynomos_peer::{BookCover, StoreError, StoreResult};
use bathynomos_save::Digest;
use tracing::{debug, warn};

use super::lock;
use crate::disk;
use crate::named::Stamp;

/// How long a request waits for its turn. With the time that making one may take, it is less than
/// a device waits for an answer.
const PATIENCE: Duration = Duration::from_secs(5);

/// Before a cover that could not be read, or took too long, is tried again: the others must not
/// wait behind it each time that a device asks.
const TRY_AGAIN: Duration = Duration::from_secs(60 * 60);

/// Makes the cover of the book in a file small, in a process that can do nothing else. `None` for
/// a book without one. The outer error is that of a program that cannot run.
pub type ReadCover = Box<dyn Fn(File) -> io::Result<Result<Option<Vec<u8>>, Unread>> + Send + Sync>;

/// The covers, as files named by the digests of those of the books. An empty one says that the
/// book has none.
pub struct Covers {
    directory: PathBuf,
    read_cover: ReadCover,
    patience: Duration,
    making: Mutex<Making>,
    /// Told each time that one was made.
    made: Condvar,
}

#[derive(Default)]
struct Making {
    /// Whether one is made now. They are made one at a time: a page of covers must not take the
    /// whole machine.
    is_busy: bool,
    /// Those that could not be read, and when.
    failed: HashMap<Digest, Instant>,
}

/// The right to make a cover, until it is dropped.
struct Turn<'a>(&'a Covers);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(&self.0.making).is_busy = false;
        self.0.made.notify_all();
    }
}

impl Covers {
    /// Those kept in `data`, the directory of the service.
    pub fn open(data: &Path, read_cover: ReadCover) -> io::Result<Self> {
        let directory = data.join("book-covers");
        fs::create_dir_all(&directory)?;
        disk::sync_dir(data)?;
        Ok(Self {
            directory,
            read_cover,
            patience: PATIENCE,
            making: Mutex::default(),
            made: Condvar::new(),
        })
    }

    /// The cover of the book whose file has this digest. `open` gives that file, which is only
    /// read when the cover was not made yet.
    pub(super) fn get(
        &self,
        digest: &Digest,
        open: impl FnOnce() -> StoreResult<File>,
    ) -> StoreResult<BookCover> {
        if let Some(cover) = self.kept(digest)? {
            return Ok(cover);
        }
        let Some(_turn) = self.turn(digest) else {
            return Ok(BookCover::Later);
        };
        // Another device may have asked for the same one meanwhile.
        match self.kept(digest)? {
            Some(cover) => Ok(cover),
            None => self.make(digest, open()?),
        }
    }

    /// `None` when it does not come soon, or for a cover that could not be read lately.
    fn turn(&self, digest: &Digest) -> Option<Turn<'_>> {
        let waited = |making: &mut Making| making.is_busy && !making.failed.contains_key(digest);
        let making = lock(&self.making);
        let waiting = self.made.wait_timeout_while(making, self.patience, waited);
        let (mut making, _) = waiting.unwrap_or_else(PoisonError::into_inner);
        making.failed.retain(|_, since| since.elapsed() < TRY_AGAIN);
        if making.is_busy || making.failed.contains_key(digest) {
            return None;
        }
        making.is_busy = true;
        Some(Turn(self))
    }

    fn kept(&self, digest: &Digest) -> io::Result<Option<BookCover>> {
        match fs::read(self.path(digest)) {
            Ok(cover) => Ok(Some(told(cover))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn make(&self, digest: &Digest, file: File) -> StoreResult<BookCover> {
        let before = Stamp::of(&file.metadata()?);
        let cover = match (self.read_cover)(file.try_clone()?)? {
            Ok(cover) => cover.unwrap_or_default(),
            Err(why @ (Unread::Unreadable | Unread::NotConfined)) => {
                warn!(%digest, %why, "the cover of a book is left for later");
                lock(&self.making).failed.insert(*digest, Instant::now());
                return Ok(BookCover::Later);
            }
            Err(why) => {
                debug!(%digest, %why, "the cover of a book cannot be read");
                Vec::new()
            }
        };
        if Stamp::of(&file.metadata()?) != before {
            return Err(StoreError::Gone);
        }
        if let Err(error) = self.keep(digest, &cover) {
            warn!(%digest, %error, "cannot keep the cover of a book");
        }
        Ok(told(cover))
    }

    /// Puts a cover on the disk, unless that would take the room of the saves.
    fn keep(&self, digest: &Digest, cover: &[u8]) -> io::Result<()> {
        if disk::room(&self.directory, disk::RESERVE_OF_GAMES)? < cover.len() as u64 {
            return Ok(());
        }
        let new = self.directory.join("new");
        let mut file = File::create(&new)?;
        file.write_all(cover)?;
        file.sync_all()?;
        disk::put(&new, &self.path(digest))
    }

    /// Deletes the covers of the files that are not among `files`.
    pub(super) fn retain(&self, files: &HashSet<Digest>) {
        if let Err(error) = self.try_retain(files) {
            warn!(%error, "cannot delete the covers of books that are gone");
        }
    }

    fn try_retain(&self, files: &HashSet<Digest>) -> io::Result<()> {
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let digest = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok());
            // One that is being written has another name.
            if digest.is_some_and(|digest| !files.contains(&digest)) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn path(&self, digest: &Digest) -> PathBuf {
        self.directory.join(digest.to_string())
    }
}

fn told(cover: Vec<u8>) -> BookCover {
    if cover.is_empty() {
        BookCover::Missing
    } else {
        BookCover::Picture(cover)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    type Outcome = Result<(), Box<dyn std::error::Error>>;

    fn quick(covers: &Covers) -> StoreResult<BookCover> {
        covers.get(&Digest::of(b"quick"), || Ok(tempfile::tempfile()?))
    }

    fn slow(covers: &Covers) -> StoreResult<BookCover> {
        covers.get(&Digest::of(b"slow"), || {
            let mut file = tempfile::tempfile()?;
            file.write_all(b"slow")?;
            Ok(file)
        })
    }

    #[test]
    fn a_slow_book_holds_up_no_other_for_long() -> Outcome {
        let root = tempfile::tempdir()?;
        let (started, is_started) = mpsc::channel();
        let (finish, is_finished) = mpsc::channel::<()>();
        let is_finished = Mutex::new(is_finished);
        let read_cover = move |file: File| {
            if file.metadata()?.len() == 0 {
                return Ok(Ok(Some(b"a cover".to_vec())));
            }
            started.send(()).map_err(io::Error::other)?;
            lock(&is_finished).recv().map_err(io::Error::other)?;
            Ok(Err(Unread::Unreadable))
        };
        let mut covers = Covers::open(root.path(), Box::new(read_cover))?;
        let picture = BookCover::Picture(b"a cover".to_vec());
        covers.patience = Duration::ZERO;
        thread::scope(|scope| -> Outcome {
            let making = scope.spawn(|| slow(&covers));
            is_started.recv()?;
            assert_eq!(quick(&covers)?, BookCover::Later);
            finish.send(())?;
            let late = making.join().map_err(|_| "it panicked")??;
            assert_eq!(late, BookCover::Later);
            Ok(())
        })?;
        // It is not opened again so soon.
        let again = covers.get(&Digest::of(b"slow"), || Err(StoreError::Gone))?;
        assert_eq!(again, BookCover::Later);

        // Whoever waits gets a turn as soon as the slow one ends, whoever else waited for it.
        lock(&covers.making).failed.clear();
        covers.patience = Duration::MAX;
        thread::scope(|scope| -> Outcome {
            let slow: Vec<_> = (0..3).map(|_| scope.spawn(|| slow(&covers))).collect();
            is_started.recv()?;
            let quick = scope.spawn(|| quick(&covers));
            finish.send(())?;
            assert_eq!(quick.join().map_err(|_| "it panicked")??, picture);
            for slow in slow {
                let late = slow.join().map_err(|_| "it panicked")??;
                assert_eq!(late, BookCover::Later);
            }
            Ok(())
        })
    }
}
