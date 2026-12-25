//! A native game, or an app that works with saves, which a recipe installs in a VM scenario;
//! README.md says what they do.

mod controller;
mod exchange;
mod network;
mod sound;
mod window;

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use clap::Parser;

use crate::controller::Press;

/// How often a byte is added to `played`.
const TICK: Duration = Duration::from_millis(100);

/// What the preparation leaves of the player's file, in the home directory.
const PREPARED: &str = "prepared";

/// The content of the player's file.
const ORIGINAL: &str = "original\n";

#[derive(Parser)]
enum Command {
    /// Copies the player's file into the home directory.
    Prepare { original: PathBuf },
    /// Plays until it is stopped.
    Play,
    /// Moves something between the saves of the games in a directory, until it is stopped.
    Exchange { games: PathBuf },
}

fn main() -> Result<()> {
    let home = PathBuf::from(env::var_os("HOME").context("HOME is not set")?);
    match Command::parse() {
        Command::Prepare { original } => {
            fs::copy(&original, home.join(PREPARED))
                .with_context(|| format!("cannot copy {}", original.display()))?;
            Ok(())
        }
        Command::Play => play(&home),
        Command::Exchange { games } => exchange(home, games),
    }
}

fn play(home: &Path) -> Result<()> {
    let prepared = fs::read_to_string(home.join(PREPARED)).context("nothing was prepared")?;
    ensure!(prepared == ORIGINAL, "{prepared:?} was prepared");

    let presses = home.join("presses");
    follow_controllers(move |_| append(&presses, "."));
    beside_the_window(sound::play);
    beside_the_window(network::check);
    let played = home.join("played");
    beside_the_window(move || {
        loop {
            thread::sleep(TICK);
            append(&played, ".")?;
        }
    });
    // The program starts in its own directory.
    window::show(
        || append(Path::new("picture"), "."),
        |text| append(&home.join("typed"), text),
    )
}

fn exchange(home: PathBuf, games: PathBuf) -> Result<()> {
    let (pressed, presses) = mpsc::channel();
    follow_controllers(move |press| Ok(pressed.send(press)?));
    beside_the_window(move || exchange::run(&home, &games, presses));
    window::show(|| Ok(()), |_| Ok(()))
}

/// Calls `pressed` each time a button of any controller goes down.
fn follow_controllers(pressed: impl FnMut(Press) -> Result<()> + Clone + Send + 'static) {
    beside_the_window(move || {
        controller::follow(|controller| {
            let pressed = pressed.clone();
            beside_the_window(move || controller::follow_presses(controller, pressed));
        })
    });
}

/// Runs `work` in a thread of its own; the game ends with it if it fails.
fn beside_the_window(work: impl FnOnce() -> Result<()> + Send + 'static) {
    thread::spawn(|| {
        if let Err(error) = work() {
            eprintln!("{error:#}");
            process::exit(1);
        }
    });
}

fn append(path: &Path, text: &str) -> Result<()> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .with_context(|| format!("cannot write {}", path.display()))
}
