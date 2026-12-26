//! The folders of a save that a store keeps too: copied from the save directory to be compared
//! and sent, and put there when they come from the store.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::FileTypeExt as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use sha2::{Digest as _, Sha256};

use super::emptied;
use crate::library::sync_dir;
use crate::saves::{delete_dir, entries};

/// The folders of a save, by the store's names: the path of each in the save directory.
pub(super) type Places = BTreeMap<String, String>;

/// A copy of a save, a directory for each of its [`Places`].
pub(super) struct Copy {
    pub directory: PathBuf,
    /// Of its files and their names; `None` without any.
    pub digest: Option<String>,
    /// When a file was last written.
    pub written: SystemTime,
}

impl Copy {
    /// Copies `places` of the save directory `save_dir` to `to`, which is emptied. A place that
    /// cannot be read, or that a link leads to, is an error and not a missing save.
    pub(super) fn take(save_dir: &Path, places: &Places, to: &Path) -> io::Result<Self> {
        let to = emptied(to)?;
        for (name, place) in places {
            let copied = to.join(name);
            match find(save_dir, place)? {
                Some(place) => copy_files(&place, &copied)?,
                None => fs::create_dir(copied)?,
            }
        }
        Self::read(to)
    }

    /// Looks at a copy that is in `directory`. It holds files and directories alone.
    pub(super) fn read(directory: PathBuf) -> io::Result<Self> {
        let mut files = Vec::new();
        let mut pending = vec![directory.clone()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(directory)? {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    pending.push(entry.path());
                } else if kind.is_file() {
                    files.push(entry.path());
                } else {
                    return Err(io::Error::other("a save holds what is no file"));
                }
            }
        }
        files.sort();
        let mut hasher = Sha256::new();
        let mut written = SystemTime::UNIX_EPOCH;
        for path in &files {
            let mut file = File::open(path)?;
            let metadata = file.metadata()?;
            written = written.max(metadata.modified()?);
            let name = path.strip_prefix(&directory).unwrap_or(path);
            let name = OsStr::as_bytes(name.as_os_str());
            for length in [name.len() as u64, metadata.len()] {
                hasher.update(length.to_le_bytes());
            }
            hasher.update(name);
            io::copy(&mut file, &mut Hashed(&mut hasher))?;
        }
        let digest = (!files.is_empty()).then(|| {
            let digest = hasher.finalize();
            digest.iter().map(|byte| format!("{byte:02x}")).collect()
        });
        Ok(Self {
            directory,
            digest,
            written,
        })
    }

    /// Moves the copy to `save_dir`: each of `places` holds its folder of the copy and nothing
    /// else, and is empty without one.
    pub(super) fn put(&self, save_dir: &Path, places: &Places) -> io::Result<()> {
        // A folder can be in another, which is then replaced before it.
        let mut places: Vec<_> = places.iter().collect();
        places.sort_by_key(|(_, place)| place.len());
        for (name, place) in places {
            let place = make_way(save_dir, place)?;
            match fs::rename(self.directory.join(name), &place) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(place)?,
                moved => moved?,
            }
        }
        Ok(())
    }
}

struct Hashed<'a>(&'a mut Sha256);

impl io::Write for Hashed<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The directory `path` below `root`; `None` when it is not there, or when an overlay left
/// something to hide it.
fn find(root: &Path, path: &str) -> io::Result<Option<PathBuf>> {
    let mut directory = root.to_owned();
    for name in path.split('/') {
        directory.push(name);
        let kind = match fs::symlink_metadata(&directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            found => found?.file_type(),
        };
        if kind.is_char_device() {
            return Ok(None);
        }
        if !kind.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
    }
    Ok(Some(directory))
}

/// Copies the files of `from` to the new directory `to`. Links, and what an overlay leaves to
/// hide a file of the game, are nothing that a store keeps.
fn copy_files(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in entries(from)? {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_files(&path, &target)?;
        } else if kind.is_file() {
            fs::copy(&path, &target)?;
            File::open(&target)?.set_modified(fs::metadata(&path)?.modified()?)?;
        }
    }
    Ok(())
}

/// Clears `path` of the save directory `save_dir`, whose directories are created. What an
/// overlay left there to hide a directory of the game goes too, and so does a link.
fn make_way(save_dir: &Path, path: &str) -> io::Result<PathBuf> {
    let mut place = save_dir.to_owned();
    let mut names = path.split('/').peekable();
    while let Some(name) = names.next() {
        place.push(name);
        let is_directory = match fs::symlink_metadata(&place) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            found => Some(found?.is_dir()),
        };
        match (is_directory, names.peek().is_some()) {
            (Some(true), true) => continue,
            (Some(true), false) => delete_dir(&place)?,
            (Some(false), _) => fs::remove_file(&place)?,
            (None, _) => {}
        }
        if names.peek().is_some() {
            fs::create_dir(&place)?;
        }
    }
    Ok(place)
}

/// Writes the file `name` of `directory` whole or not at all.
pub(super) fn write_json(directory: &Path, name: &str, value: &impl Serialize) -> io::Result<()> {
    let beside = directory.join(format!("{name}.new"));
    match fs::remove_file(&beside) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        removed => removed?,
    }
    let mut file = File::create_new(&beside)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    fs::rename(&beside, directory.join(name))?;
    sync_dir(directory)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_copy_holds_the_files_of_the_places_and_goes_back_to_them() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = |name: &str| root.path().join(name);
        fs::create_dir_all(path("save/user/quest/deep"))?;
        fs::write(path("secret"), "secret")?;
        fs::write(path("save/user/quest/deep/slot"), "1")?;
        fs::write(path("save/user/quest").join(OsStr::from_bytes(b"\xff")), "")?;
        symlink(path("secret"), path("save/user/quest/linked"))?;
        let places = [("a", "user/quest"), ("b", "user/missing")];
        let places = Places::from(places.map(|(name, place)| (name.into(), place.into())));
        let copy = Copy::take(&path("save"), &places, &path("copy"))?;
        assert_eq!(fs::read_dir(path("copy/a"))?.count(), 2);
        assert_eq!(fs::read_dir(path("copy/b"))?.count(), 0);

        let digest = copy.digest.ok_or("no digest")?;
        fs::write(path("save/user/quest/deep/slot"), "2")?;
        let changed = Copy::take(&path("save"), &places, &path("changed"))?;
        assert!(changed.digest.is_some_and(|changed| changed != digest));

        fs::create_dir(path("save/other"))?;
        Copy::read(path("copy"))?.put(&path("save"), &places)?;
        assert_eq!(fs::read(path("save/user/quest/deep/slot"))?, b"1");
        assert!(!path("save/user/quest/linked").exists());
        assert!(path("save/user/missing").is_dir() && path("save/other").is_dir());
        let again = Copy::take(&path("save"), &places, &path("copy"))?;
        assert_eq!(again.digest, Some(digest));

        symlink("a", path("copy/e"))?;
        assert!(Copy::read(path("copy")).is_err());
        assert_eq!(Copy::read(emptied(&path("copy"))?)?.digest, None);
        Ok(())
    }

    #[test]
    fn a_place_that_a_link_or_a_file_took_is_no_missing_save() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = |name: &str| root.path().join(name);
        fs::create_dir_all(path("save/user"))?;
        fs::create_dir(path("elsewhere"))?;
        symlink(path("elsewhere"), path("save/user/linked"))?;
        fs::write(path("save/user/file"), "")?;
        for place in ["user/linked", "user/linked/deep", "user/file"] {
            let places = Places::from([("a".to_owned(), place.to_owned())]);
            assert!(Copy::take(&path("save"), &places, &path("copy")).is_err());
        }
        Ok(())
    }
}
