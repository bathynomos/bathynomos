//! The controllers, which an app behind another program must not hear: a program reads them
//! itself, and keeps those that it opened.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use rustix::fs::major;
use rustix::io::Errno;

/// The directory of their devices.
pub const DEVICES: &str = "/dev/input";

/// The kernel's number for every device that is in it.
const INPUT_MAJOR: u32 = 13;

/// Whether a process of the unit holds an input device. Fails when one cannot be looked
/// into, as the kernel has it for a program whose file cannot be read or that asked for it.
pub fn are_held() -> anyhow::Result<bool> {
    for process in fs::read_dir("/proc").context("cannot read /proc")? {
        let process = process.context("cannot read /proc")?.path();
        let is_process = process
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().iter().all(u8::is_ascii_digit));
        if is_process
            && holds_input(&process)
                .with_context(|| format!("cannot look into {}", process.display()))?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Each thread is asked, since it can have files of its own.
fn holds_input(process: &Path) -> io::Result<bool> {
    for thread in entries(&process.join("task"))? {
        for file in entries(&thread.join("fd"))? {
            match fs::metadata(&file) {
                Ok(file) if file.file_type().is_char_device() => {
                    if major(file.rdev()) == INPUT_MAJOR {
                        return Ok(true);
                    }
                }
                Err(error) if !is_gone(&error) => return Err(error),
                _ => {}
            }
        }
    }
    Ok(false)
}

/// What is in a directory of `/proc`; nothing once its process has ended.
fn entries(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let read = || {
        fs::read_dir(directory)?
            .map(|entry| Ok(entry?.path()))
            .collect()
    };
    match read() {
        Err(error) if is_gone(&error) => Ok(Vec::new()),
        entries => entries,
    }
}

fn is_gone(error: &io::Error) -> bool {
    error.kind() == ErrorKind::NotFound || Errno::from_io_error(error) == Some(Errno::SRCH)
}
