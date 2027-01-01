//! bathynomos-app: the multimedia of BathynomOS in a window of its own, for a computer or a
//! phone, driven with a controller, a finger or a keyboard.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

use anyhow::Context;
use bathynomos_controller::buttons::Button;
use bathynomos_controller::{Change, Heard};
use bathynomos_media::Books;
use bathynomos_media_pages::MediaSpace;
use bathynomos_reader_core::copies::Store;
use bathynomos_reader_core::drive::Drives;
use bathynomos_reader_core::files;
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::state::DRIVES;
use bathynomos_reader_core::worker::Kept;
use clap::Parser;
use cxx_qt::Threading;
use tracing::error;
use tracing_subscriber::EnvFilter;

mod window;

const BUTTONS: &[Button] = &[
    Button::Up,
    Button::Down,
    Button::Left,
    Button::Right,
    Button::Confirm,
    Button::Back,
    Button::Menu,
    Button::Previous,
    Button::Next,
    Button::Action,
    Button::LeftTrigger,
    Button::RightTrigger,
];

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// What holds the books and the comics.
    #[arg(value_name = "DIRECTORY", required = true)]
    directories: Vec<PathBuf>,
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match run(&Cli::parse()) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => {
            error!(code, "the event loop failed");
            ExitCode::FAILURE
        }
        Err(error) => {
            error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn kept() -> anyhow::Result<Kept> {
    let directory = files::state().context("there is no home directory")?;
    Ok(Kept::new(directory))
}

/// What is in these directories.
fn drives(directories: &[PathBuf]) -> anyhow::Result<Arc<Drives>> {
    let kept = kept()?;
    let places = kept
        .places()
        .context("cannot read where the books were left")?;
    let insides = kept.insides().context("cannot read what the books tell")?;
    let covers =
        files::cache().and_then(|cache| files::covers_of_drives(cache.join("covers-of-drives")));
    let drives = Drives::new(DRIVES, places)
        .keeping(covers)
        .reading_inside(insides);
    drives.show(directories);
    Ok(Arc::new(drives))
}

/// The books of the drives and of the servers.
fn library(drives: Arc<Drives>) -> anyhow::Result<Arc<Library>> {
    let kept = kept()?;
    let data = files::data().context("there is no home directory")?;
    let covers = files::cache().and_then(|cache| files::covers(cache.join("covers")));
    let store = Store::new(data.join("books"));
    Library::open(&kept, store, covers, None, None, drives).context("cannot read what was kept")
}

fn run(cli: &Cli) -> anyhow::Result<i32> {
    let drives = drives(&cli.directories)?;
    let library = library(Arc::clone(&drives))?;
    let source = Arc::new(Books::new(Arc::clone(library.shelves())));
    window::run(source, library, kept()?, |space| {
        read_inside(space, drives)?;
        listen(space)
    })
}

/// Opens the books that are new, for the title and the series that they tell themselves:
/// until then, they are shown by the names of their files.
fn read_inside(space: &MediaSpace, drives: Arc<Drives>) -> anyhow::Result<()> {
    let there = space.qt_thread();
    thread::Builder::new()
        .name("insides".to_owned())
        .spawn(move || {
            if drives.read_inside() {
                // The window may have closed.
                let _ = there.queue(|space| space.read_again());
            }
        })
        .context("cannot start a thread")?;
    Ok(())
}

/// Hears the controllers for these pages.
fn listen(space: &MediaSpace) -> anyhow::Result<()> {
    let there = space.qt_thread();
    bathynomos_controller::listen(BUTTONS, true, move |heard| {
        there
            .queue(move |space| match heard {
                Heard::Button(device, Change::Pressed(button)) => space.press(device, button),
                Heard::Button(device, Change::Released(button)) => space.release(device, button),
                Heard::Hand(hand) => space.take_hand(hand.labels, hand.confirms_right),
            })
            .is_ok()
    })
    .context("cannot listen to the controllers")?;
    Ok(())
}
