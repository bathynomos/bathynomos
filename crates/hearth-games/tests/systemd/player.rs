//! An app that can go on behind another program, run by `hearth-native`: it plays, holds every
//! input device it may open, and lets go of them when it is told to.

use std::fs::{self, File};
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;

use anyhow::Context as _;

/// The file of its home where it writes each line it is told, and how many devices it sees
/// then.
pub const HEARD: &str = "heard";

const DEVICES: &str = "/dev/input";

pub fn run() -> anyhow::Result<()> {
    let variable = |name| std::env::var_os(name).with_context(|| format!("{name} is unset"));
    let mut heard = File::create(Path::new(&variable("HOME")?).join(HEARD))?;
    let mut held = open_devices()?;
    let mut stream = UnixStream::connect(variable("HEARTH_APP")?)?;
    stream.write_all(b"media-control\nmedia-title A song\nmedia-state playing\n")?;
    for line in BufReader::new(stream).lines() {
        let line = line?;
        match line.as_str() {
            "background" => held.clear(),
            "foreground" => held = open_devices()?,
            _ => {}
        }
        writeln!(heard, "{line}, {} devices", count_devices()?)?;
    }
    Ok(())
}

fn open_devices() -> anyhow::Result<Vec<File>> {
    let devices = fs::read_dir(DEVICES)?;
    Ok(devices
        .flatten()
        .filter_map(|device| File::open(device.path()).ok())
        .collect())
}

fn count_devices() -> anyhow::Result<usize> {
    Ok(fs::read_dir(DEVICES)?.count())
}
