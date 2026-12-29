//! The files of a save or of a game that this console gives, to read.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use bathynomos_peer::{SMALL_FILE, SMALL_FILES_BYTES};
use bathynomos_save::{Contents, Digest, Entry};
use rustix::fs::OFlags;

use super::kept::FILES_DIR;

/// The path and the size of each file below a directory, by its digest.
pub(super) struct Sources {
    directory: PathBuf,
    files: HashMap<Digest, (String, u64)>,
}

impl Sources {
    /// Files that are in `directory` as `contents` has them.
    pub fn of(directory: PathBuf, contents: &Contents) -> Self {
        let files = contents.entries().filter_map(|(path, entry)| match entry {
            Entry::File { digest, size, .. } => Some((*digest, (path.to_owned(), *size))),
            _ => None,
        });
        Self {
            directory,
            files: files.collect(),
        }
    }

    /// Those of a save kept in `directory`, each under its digest.
    pub fn kept(directory: PathBuf, contents: &Contents) -> Self {
        let files = contents.files().into_iter();
        Self {
            directory: directory.join(FILES_DIR),
            files: files
                .map(|(digest, size)| (digest, (digest.to_string(), size)))
                .collect(),
        }
    }

    pub fn open(&self, digest: &Digest) -> io::Result<Option<File>> {
        match self.files.get(digest) {
            Some((path, _)) => open_below(&self.directory, path),
            None => Ok(None),
        }
    }

    /// The bytes of small files, one file after the other, each cut or filled to the size that
    /// it was offered with; `None` when one is there no more, is not small, or for more bytes
    /// than a request has.
    pub fn read_small(&self, digests: &[Digest]) -> io::Result<Option<Vec<u8>>> {
        let mut bytes = Vec::new();
        for digest in digests {
            let Some((path, size)) = self.files.get(digest) else {
                return Ok(None);
            };
            if *size > SMALL_FILE || bytes.len() as u64 + size > SMALL_FILES_BYTES {
                return Ok(None);
            }
            let Some(file) = open_below(&self.directory, path)? else {
                return Ok(None);
            };
            let end = bytes.len() + usize::try_from(*size).map_err(io::Error::other)?;
            file.take(*size).read_to_end(&mut bytes)?;
            bytes.resize(end, 0);
        }
        Ok(Some(bytes))
    }
}

/// Opens the file at `path` below `root` to read it, through no link.
fn open_below(root: &Path, path: &str) -> io::Result<Option<File>> {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    let Some(parent) = crate::tree::find(root, parent) else {
        return Ok(None);
    };
    let opened = rustix::fs::open(
        parent.join(name),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        rustix::fs::Mode::empty(),
    );
    match opened {
        Ok(file) => {
            let file = File::from(file);
            Ok(file.metadata()?.is_file().then_some(file))
        }
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::LOOP) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
