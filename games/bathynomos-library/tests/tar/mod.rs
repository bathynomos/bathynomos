//! Archives of `tar`, for the tests of recipes.

use std::fs::File;
use std::io::{self, Seek as _, SeekFrom};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use bathynomos_games::{Packed, Unpacking};
use bathynomos_library::{UnpackFailed, Unpacker};

/// Unpacks with `tar`, which also stands for the reader of the file system of an AppImage.
pub struct Tar;

impl Unpacker for Tar {
    fn unpack(
        &self,
        unpacking: Unpacking<'_>,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), UnpackFailed> {
        let unpack = || -> io::Result<bool> {
            let mut archive = File::open(unpacking.archive)?;
            if let Packed::SquashFs { offset } = unpacking.format {
                archive.seek(SeekFrom::Start(offset))?;
            }
            let mut tar = Command::new("tar")
                .args(["--extract", "--directory"])
                .arg(unpacking.directory)
                .stdin(archive)
                .stderr(std::process::Stdio::null())
                .spawn()?;
            loop {
                if let Some(status) = tar.try_wait()? {
                    return Ok(status.success());
                }
                if is_stopped() {
                    tar.kill()?;
                }
                thread::sleep(Duration::from_millis(1));
            }
        };
        match unpack() {
            Ok(true) => Ok(()),
            _ => Err(UnpackFailed),
        }
    }
}

/// A tar archive of what `fill` puts in a directory.
pub fn tar(
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fill(dir.path())?;
    let output = Command::new("tar")
        .args(["--create", "--file=-", "--directory"])
        .arg(dir.path())
        .arg(".")
        .output()?;
    Ok(output.stdout)
}
