//! The covers of the books, made small when they are first asked for. Losing one costs nothing but
//! making it again.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bathynomos_book_files::Unread;
use bathynomos_peer::{StoreError, StoreResult};
use bathynomos_save::Digest;
use tracing::{debug, warn};

use super::lock;
use crate::disk;
use crate::named::Stamp;

/// Makes the cover of the book in a file small, in a process that can do nothing else. `None` for
/// a book without one. The outer error is that of a program that cannot run.
pub type ReadCover = Box<dyn Fn(File) -> io::Result<Result<Option<Vec<u8>>, Unread>> + Send + Sync>;

/// The covers, as files named by the digests of those of the books. An empty one says that the
/// book has none.
pub struct Covers {
    directory: PathBuf,
    read_cover: ReadCover,
    /// Held while one is made: a page of covers must not take the whole machine.
    making: Mutex<()>,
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
            making: Mutex::default(),
        })
    }

    /// The cover of the book whose file has this digest. `open` gives that file, which is only
    /// read when the cover was not made yet.
    pub(super) fn get(
        &self,
        digest: &Digest,
        open: impl FnOnce() -> StoreResult<File>,
    ) -> StoreResult<Option<Vec<u8>>> {
        let cover = match self.kept(digest)? {
            Some(cover) => cover,
            None => {
                let _making = lock(&self.making);
                // Another device may have asked for the same one meanwhile.
                match self.kept(digest)? {
                    Some(cover) => cover,
                    None => self.make(digest, open()?)?,
                }
            }
        };
        Ok(Some(cover).filter(|cover| !cover.is_empty()))
    }

    fn kept(&self, digest: &Digest) -> io::Result<Option<Vec<u8>>> {
        match fs::read(self.path(digest)) {
            Ok(cover) => Ok(Some(cover)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn make(&self, digest: &Digest, file: File) -> StoreResult<Vec<u8>> {
        let before = Stamp::of(&file.metadata()?);
        let cover = match (self.read_cover)(file.try_clone()?)? {
            Ok(cover) => cover.unwrap_or_default(),
            Err(why @ (Unread::Unreadable | Unread::NotConfined)) => {
                return Err(StoreError::Other(why.to_string()));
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
        Ok(cover)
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
        let _making = lock(&self.making);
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
            if !digest.is_some_and(|digest| files.contains(&digest)) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn path(&self, digest: &Digest) -> PathBuf {
        self.directory.join(digest.to_string())
    }
}
