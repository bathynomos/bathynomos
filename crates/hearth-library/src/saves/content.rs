//! Copies of a save, or of the parts of it that another machine knows too.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use sha2::{Digest as _, Sha256};

use super::entries;
use crate::library::sync_dir;
use crate::tree::find;

/// The folders of a save that are copied, by a name for each: its path in the save directory.
pub(crate) type Places = BTreeMap<String, String>;

/// A copy of a save, a directory for each of its [`Places`].
pub(crate) struct Copy {
    pub directory: PathBuf,
    /// Of its files and their names; `None` without any.
    pub digest: Option<String>,
    /// When a file was last written.
    pub written: SystemTime,
}

impl Copy {
    /// Copies `places` of the save directory `save_dir` to the empty directory `to`. A place
    /// that a link leads to is taken for a missing one: a game may have put it there.
    pub(crate) fn take(save_dir: &Path, places: &Places, to: &Path) -> io::Result<Self> {
        for (name, place) in places {
            let copied = to.join(name);
            match find(save_dir, place) {
                Some(place) => copy_files(&place, &copied)?,
                None => fs::create_dir(copied)?,
            }
        }
        Self::read(to.to_owned())
    }

    /// Looks at a copy that is in `directory`. It holds files and directories alone.
    pub(crate) fn read(directory: PathBuf) -> io::Result<Self> {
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
            let file = File::open(path)?;
            let metadata = file.metadata()?;
            written = written.max(metadata.modified()?);
            let name = path.strip_prefix(&directory).unwrap_or(path);
            let name = OsStr::as_bytes(name.as_os_str());
            for length in [name.len() as u64, metadata.len()] {
                hasher.update(length.to_le_bytes());
            }
            hasher.update(name);
            let mut file = BufReader::new(file);
            loop {
                let part = file.fill_buf()?;
                if part.is_empty() {
                    break;
                }
                hasher.update(part);
                let read = part.len();
                file.consume(read);
            }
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
}

/// Copies the files of `from` to the new directory `to`. Links, and what an overlay leaves to
/// hide a file of the game, are no part of a save.
pub(crate) fn copy_files(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in entries(from)? {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_files(&path, &target)?;
        } else if kind.is_file() {
            fs::copy(&path, &target)?;
            let written = fs::metadata(&path)?.modified()?;
            File::options()
                .append(true)
                .open(&target)?
                .set_modified(written)?;
        }
    }
    Ok(())
}

/// The directory at `path`, empty.
pub(crate) fn emptied(path: &Path) -> io::Result<PathBuf> {
    super::delete_dir(path)?;
    fs::create_dir(path)?;
    Ok(path.to_owned())
}

/// Syncs all of the file system of `directory`.
pub(crate) fn sync_all(directory: &Path) -> io::Result<()> {
    Ok(rustix::fs::syncfs(File::open(directory)?)?)
}

/// Writes the file `name` of `directory` whole or not at all.
pub(crate) fn write_json(directory: &Path, name: &str, value: &impl Serialize) -> io::Result<()> {
    let beside = directory.join(format!("{name}.new"));
    fs::write(&beside, serde_json::to_vec(value)?)?;
    File::open(&beside)?.sync_all()?;
    fs::rename(&beside, directory.join(name))?;
    sync_dir(directory)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::fs::symlink;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_copy_holds_the_files_of_the_places_and_follows_no_link() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = |name: &str| root.path().join(name);
        fs::create_dir_all(path("save/user/quest/deep"))?;
        fs::create_dir_all(path("secret"))?;
        fs::write(path("secret/session"), "secret")?;
        fs::write(path("save/user/quest/deep/slot"), "1")?;
        fs::write(path("save/user/quest").join(OsStr::from_bytes(b"\xff")), "")?;
        symlink(path("secret"), path("save/user/quest/linked"))?;
        symlink(path("secret"), path("save/user/other"))?;
        symlink(path("secret"), path("save/parent"))?;
        let places = [
            ("a", "user/quest"),
            ("b", "user/other"),
            ("c", "parent/session"),
            ("d", "user/missing"),
        ];
        let places = Places::from(places.map(|(name, place)| (name.into(), place.into())));
        let copy = Copy::take(&path("save"), &places, &emptied(&path("copy"))?)?;
        assert_eq!(fs::read_dir(path("copy/a"))?.count(), 2);
        for empty in ["b", "c", "d"] {
            assert_eq!(fs::read_dir(path("copy").join(empty))?.count(), 0);
        }

        let digest = copy.digest.ok_or("no digest")?;
        fs::write(path("save/user/quest/deep/slot"), "2")?;
        let copy = Copy::take(&path("save"), &places, &emptied(&path("copy"))?)?;
        assert!(copy.digest.is_some_and(|changed| changed != digest));

        symlink("a", path("copy/e"))?;
        assert!(Copy::read(path("copy")).is_err());
        assert_eq!(Copy::read(emptied(&path("copy"))?)?.digest, None);
        Ok(())
    }
}
