//! Follows the drives plugged into the console: tells what is on them each time
//! that one comes or goes.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_kit::files;
use bathynomos_kit::mounts::Mounts;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::decoder::Decoder;
use crate::descriptions::{self, Description, Nfo};
use crate::drive::{self, Contents, Drive, Files, Found};

/// While the files are read, what is known is told, and kept, this often.
const TOLD_EVERY: Duration = Duration::from_secs(10);

/// What was read in the files, which is slow to read again.
#[derive(Debug)]
pub struct Book {
    file: PathBuf,
    read: Read,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Read {
    /// By [`Found::id`].
    videos: HashMap<String, Video>,
    descriptions: HashMap<PathBuf, Told>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Video {
    changed: Option<Timestamp>,
    contents: Contents,
}

#[derive(Debug, Serialize, Deserialize)]
struct Told {
    size: u64,
    changed: Option<Timestamp>,
    /// `None` when it tells nothing.
    description: Option<Description>,
}

/// A file to read.
#[derive(Debug, Clone, Copy)]
enum File<'a> {
    Video(&'a Found),
    Description(&'a Nfo),
}

pub enum News {
    /// What is on the drives.
    Read(Box<Drive>),
    /// Whether a drive is there, when the application may not read any.
    Closed { is_plugged: bool },
}

/// Keeps the drives for the film that plays: what can wait does not read them
/// then.
#[derive(Debug, Default)]
pub struct Gate {
    is_closed: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    pub fn close(&self, is_closed: bool) {
        *self.is_closed() = is_closed;
        self.opened.notify_all();
    }

    /// Waits until it is open.
    pub fn pass(&self) {
        let is_closed = self
            .opened
            .wait_while(self.is_closed(), |is_closed| *is_closed);
        drop(is_closed);
    }

    fn is_closed(&self) -> MutexGuard<'_, bool> {
        self.is_closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Tells `report` of the drives, until it returns false: what is on them, at
/// once by the names of the files, and then with what is in those never seen
/// before, which is remembered in `file`. They are only read while `gate` is open, and
/// if the application `may_read` them.
pub fn follow(
    file: PathBuf,
    gate: Arc<Gate>,
    may_read: bool,
    decoder: Arc<dyn Decoder>,
    report: impl Fn(News) -> bool + Send + 'static,
) -> io::Result<()> {
    let mut follower = Follower {
        decoder,
        mounts: Mounts::open()?,
        book: Book::open(file),
        gate,
        may_read,
        report,
    };
    thread::Builder::new()
        .name("drives".into())
        .spawn(move || {
            if let Err(error) = follower.follow() {
                error!(%error, "the drives are not followed any more");
            }
        })?;
    Ok(())
}

struct Follower<R> {
    decoder: Arc<dyn Decoder>,
    mounts: Mounts,
    book: Book,
    gate: Arc<Gate>,
    may_read: bool,
    report: R,
}

impl<R: Fn(News) -> bool> Follower<R> {
    fn follow(&mut self) -> io::Result<()> {
        loop {
            let drives = self.mounts.drives();
            let is_heard = if self.may_read {
                let files = drive::find(&drives);
                self.tell(&files) && self.read_new(&files)?
            } else {
                let is_plugged = !drives.is_empty();
                (self.report)(News::Closed { is_plugged })
            };
            if !is_heard {
                return Ok(());
            }
            self.mounts.wait()?;
        }
    }

    /// False once nobody listens any more.
    fn tell(&self, files: &Files) -> bool {
        (self.report)(News::Read(Box::new(self.book.drive(files))))
    }

    /// Reads the files never seen before, until a drive comes or goes. False once
    /// nobody listens any more.
    fn read_new(&mut self, files: &Files) -> io::Result<bool> {
        let mut have_changed = false;
        while !have_changed {
            let started = Instant::now();
            let is_new = self.book.read_new(files, &*self.decoder, || {
                self.gate.pass();
                have_changed = self.mounts.have_changed()?;
                Ok(!have_changed && started.elapsed() < TOLD_EVERY)
            })?;
            if !is_new {
                break;
            }
            if !self.tell(files) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl Book {
    /// What was kept in `file`.
    pub fn open(file: PathBuf) -> Self {
        let read = files::read(&file).unwrap_or_else(|error| {
            warn!(%error, "the files of the drives are read again");
            None
        });
        Self {
            file,
            read: read.unwrap_or_default(),
        }
    }

    /// What these files are, as far as they were read.
    pub fn drive(&self, files: &Files) -> Drive {
        let read = |video: &Found| Some(&self.read.video(video)?.contents);
        let told = |nfo: &Nfo| self.read.told(nfo)?.description.as_ref();
        Drive::new(files, read, told)
    }

    /// Reads those never seen before, first the descriptions, which are short. It asks
    /// before each whether to `go_on`. Whether any was read.
    pub fn read_new(
        &mut self,
        files: &Files,
        decoder: &dyn Decoder,
        mut go_on: impl FnMut() -> io::Result<bool>,
    ) -> io::Result<bool> {
        let descriptions = files.descriptions().map(File::Description);
        let videos = files.videos.iter().map(File::Video);
        let mut is_new = false;
        for file in descriptions.chain(videos) {
            if self.read.has(file) {
                continue;
            }
            if !go_on()? {
                break;
            }
            match self.read.read(file, decoder) {
                Ok(()) => is_new = true,
                // It may be going away: another time.
                Err(error) => warn!(%error, "a file of the drive is not read"),
            }
        }
        if is_new && let Err(error) = files::keep(&self.file, &self.read) {
            warn!(%error, "what is on the drives is not kept");
        }
        Ok(is_new)
    }
}

impl Read {
    fn video(&self, video: &Found) -> Option<&Video> {
        let known = self.videos.get(&video.id)?;
        (known.changed == video.changed).then_some(known)
    }

    fn told(&self, nfo: &Nfo) -> Option<&Told> {
        let told = self.descriptions.get(&nfo.path)?;
        (told.size == nfo.size && told.changed == nfo.changed).then_some(told)
    }

    fn has(&self, file: File<'_>) -> bool {
        match file {
            File::Video(video) => self.video(video).is_some(),
            File::Description(nfo) => self.told(nfo).is_some(),
        }
    }

    fn read(&mut self, file: File<'_>, decoder: &dyn Decoder) -> io::Result<()> {
        match file {
            File::Video(video) => {
                let known = Video {
                    changed: video.changed,
                    contents: decoder.contents(&video.path)?,
                };
                self.videos.insert(video.id.clone(), known);
            }
            File::Description(nfo) => {
                let told = Told {
                    size: nfo.size,
                    changed: nfo.changed,
                    description: descriptions::read(&nfo.path)?,
                };
                self.descriptions.insert(nfo.path.clone(), told);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::decoder::NoFilm;

    #[test]
    fn a_description_is_read_again_once_it_changes() -> io::Result<()> {
        let drive = tempfile::tempdir()?;
        let path = drive.path().join("film.nfo");
        let nfo = |size| Nfo {
            path: path.clone(),
            size,
            changed: None,
        };
        let mut book = Read::default();
        assert!(book.read(File::Description(&nfo(1)), &NoFilm).is_err());
        assert!(!book.has(File::Description(&nfo(1))));
        for (size, title) in [(1, "One"), (2, "Two")] {
            fs::write(&path, format!("<movie><title>{title}</title></movie>"))?;
            assert!(!book.has(File::Description(&nfo(size))));
            book.read(File::Description(&nfo(size)), &NoFilm)?;
            let told = book.told(&nfo(size)).and_then(|it| it.description.as_ref());
            assert_eq!(told.and_then(|it| it.title.as_deref()), Some(title));
        }
        Ok(())
    }
}
