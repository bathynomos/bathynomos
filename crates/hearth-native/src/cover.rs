//! The picture of what an app plays, a file that the app names.

use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{FileType, Mode, OFlags, ResolveFlags, fstat, open, openat2};

/// The directory of everything that is the app's own, which it sees at the same place.
const OWN: &str = "/run/hearth";

/// Opens the regular file `path` for reading, through no link that leaves [`OWN`]: the
/// engine sees in `/proc` what the app cannot reach.
pub fn open_cover(path: &Path) -> io::Result<OwnedFd> {
    let below = path.strip_prefix(OWN).map_err(io::Error::other)?;
    let own = open(
        OWN,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let cover = openat2(
        own,
        below,
        // Without NONBLOCK, a pipe would hold up the engine.
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS,
    )?;
    if FileType::from_raw_mode(fstat(&cover)?.st_mode) != FileType::RegularFile {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(cover)
}
