//! bathynomos-player-mpv: libmpv, in a process that has no file but those that it is given.
//! It takes the orders of an application from its standard input, a socket, and ends with
//! it.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context as _, bail};
use bathynomos_player::playback::Order;
use bathynomos_player::process::{FILM, SOUND};
use bathynomos_player::wire::Wire;
use tracing::{debug, error, warn};
use tracing_subscriber::EnvFilter;

use film::Film;
use sound::Sound;

mod chip;
mod events;
mod files;
mod film;
mod memory;
mod renderer;
mod screen;
mod sound;
mod voices;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    if !bathynomos_confined::leave_files().context("cannot give up the files")? {
        warn!("this kernel lets the player open any file");
    }
    let wire = Wire::from(OwnedFd::from(bathynomos_confined::standard_input()?));
    let wire = Arc::new(wire);
    let mut arguments = std::env::args().skip(1);
    match arguments.next().as_deref() {
        Some(SOUND) => play_sound(&wire),
        Some(FILM) => play_film(&wire, arguments.next()),
        _ => bail!("nothing tells what to play"),
    }
}

fn play_sound(wire: &Arc<Wire>) -> anyhow::Result<()> {
    let reports = Arc::clone(wire);
    let mut sound = Sound::new(move |report| {
        if let Err(error) = reports.send(&report, &[] as &[File]) {
            debug!(%error, "nobody waits for what plays");
        }
    })?;
    while let Some((order, files)) = wire.receive::<Order<()>>()? {
        let mut files = files.into_iter();
        let file = |()| files.next().context("an order came without its file");
        sound.obey(order.try_map(file)?)?;
    }
    Ok(())
}

fn play_film(wire: &Arc<Wire>, chip: Option<String>) -> anyhow::Result<()> {
    let film = Film::new(wire, chip)?;
    while let Some((order, files)) = wire.receive::<bathynomos_player::film::Order>()? {
        // A film refuses some without any harm, as to go to a place once it is over.
        if let Err(error) = film.obey(&order, files) {
            error!(?order, %error, "the film did not obey");
        }
    }
    Ok(())
}
