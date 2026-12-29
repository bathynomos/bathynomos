//! The videos of the app: the colour of each frame, in hexadecimal.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::network;

/// Where the server of the harness gives its video.
const SERVER_PORT: u16 = 81;
/// Its file on a USB drive.
const FILE: &str = "drive.video";

pub fn from_the_server() -> Result<Vec<u32>> {
    let mut video = String::new();
    network::connect((network::SERVER.0, SERVER_PORT))
        .context("the server of the video is out of reach")?
        .read_to_string(&mut video)
        .context("the server gives no video")?;
    frames(&video)
}

/// The video of the drive that has one, at any depth below `drives`.
pub fn from_a_drive(drives: &Path) -> Result<Vec<u32>> {
    let path = find(drives).context("no USB drive has a video")?;
    let video =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    frames(&video)
}

fn find(directory: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(directory).ok()?;
    entries.flatten().find_map(|entry| {
        let kind = entry.file_type().ok()?;
        let path = entry.path();
        if kind.is_dir() {
            find(&path)
        } else {
            (entry.file_name() == FILE).then_some(path)
        }
    })
}

fn frames(video: &str) -> Result<Vec<u32>> {
    let frames = video
        .split_whitespace()
        .map(|colour| u32::from_str_radix(colour, 16))
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("{video:?} is not a video"))?;
    ensure!(!frames.is_empty(), "the video is empty");
    Ok(frames)
}
