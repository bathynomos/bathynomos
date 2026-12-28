//! A native game, an app used by touch, which recipes install in VM scenarios, and the engine
//! that the player brings in another; README.md says what they do.

mod controller;
mod network;
mod sound;
mod video;
mod window;

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use signal_hook::consts::SIGTERM;
use signal_hook::iterator::Signals;

use window::Input;

/// How often a byte is added to `played`.
const TICK: Duration = Duration::from_millis(100);

/// What the preparation leaves of the player's file, in the home directory.
const PREPARED: &str = "prepared";

/// The content of the player's file.
const ORIGINAL: &str = "original\n";

/// Where the console puts the file that the player imports for the engine, below its data.
const IMPORTED: &str = "imported/original.dat";

/// The content of the engine's game.
const GAME: &str = "a game of the test system\n";

/// The engine's own word for the language of the scenario's console.
const LANGUAGE: &str = "english";

/// What the engine says as it starts, and as it ends because it was asked to.
const STARTING: &str = "starting";
const EXITING: &str = "exiting";

#[derive(Parser)]
enum Command {
    /// Copies the player's file into the home directory.
    Prepare { original: PathBuf },
    /// Plays until it is stopped.
    Play,
    /// Plays the video of the server, then at a tap the one of a drive under `drives`, and ends
    /// at the next, as an app does whose button quits.
    Videos { drives: PathBuf },
    /// Plays the game `content` as an engine would, until it is stopped.
    Engine {
        /// What it keeps whatever the game.
        #[arg(long)]
        data: PathBuf,
        /// Where the player's saves of the game go.
        #[arg(long)]
        saves: PathBuf,
        /// The language of the console, in the engine's own words.
        #[arg(long)]
        language: String,
        content: PathBuf,
    },
}

fn main() -> Result<()> {
    match Command::parse() {
        Command::Prepare { original } => {
            fs::copy(&original, home()?.join(PREPARED))
                .with_context(|| format!("cannot copy {}", original.display()))?;
            Ok(())
        }
        Command::Play => {
            let home = home()?;
            check_content(&home.join(PREPARED), ORIGINAL)?;
            beside_the_window(network::check);
            // The program starts in its own directory.
            play(&home, Path::new("picture"))
        }
        Command::Engine {
            data,
            saves,
            language,
            content,
        } => run_engine(&data, &saves, &language, &content),
        Command::Videos { drives } => play_videos(&drives),
    }
}

fn home() -> Result<PathBuf> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(home.into())
}

fn play_videos(drives: &Path) -> Result<()> {
    let first = video::from_the_server()?;
    let mut drive = Some(drives);
    let mut next = || drive.take().map(video::from_a_drive).transpose();
    window::show(Input::Videos(first, &mut next), || Ok(()))
}

fn run_engine(data: &Path, saves: &Path, language: &str, content: &Path) -> Result<()> {
    let mut stops = Signals::new([SIGTERM])?;
    beside_the_window(move || {
        if stops.forever().next().is_some() {
            println!("{EXITING}");
            process::exit(0);
        }
        Ok(())
    });
    println!("{STARTING}");
    ensure!(language == LANGUAGE, "the language is {language:?}");
    check_content(content, GAME)?;
    check_content(&data.join(IMPORTED), ORIGINAL)?;
    beside_the_window(network::check_absent);
    play(saves, &saves.join("picture"))
}

fn check_content(path: &Path, expected: &str) -> Result<()> {
    let content =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(content == expected, "{} holds {content:?}", path.display());
    Ok(())
}

/// Plays, and adds to `picture` once the window shows. What it counts goes to `saves`.
fn play(saves: &Path, picture: &Path) -> Result<()> {
    let presses = saves.join("presses");
    beside_the_window(move || {
        controller::follow(|controller| {
            let presses = presses.clone();
            beside_the_window(move || {
                controller::count_presses(controller, || append(&presses, "."))
            });
        })
    });
    beside_the_window(sound::play);
    let played = saves.join("played");
    beside_the_window(move || {
        loop {
            thread::sleep(TICK);
            append(&played, ".")?;
        }
    });
    let typed = saves.join("typed");
    window::show(Input::Text(&mut |text| append(&typed, text)), || {
        append(picture, ".")
    })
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
