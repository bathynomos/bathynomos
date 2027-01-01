//! bathynomos-player-mpv: libmpv, in a process that has no file but those that it is given.
//! It takes the orders of an application from its standard input, a socket, and ends with
//! it.

use std::os::fd::OwnedFd;
use std::process::ExitCode;

use anyhow::Context as _;
use bathynomos_player::wire::Wire;
use tracing::{debug, error, warn};
use tracing_subscriber::EnvFilter;

use sound::Sound;

mod events;
mod files;
mod sound;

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
    let wire = || bathynomos_confined::standard_input().map(|it| Wire::from(OwnedFd::from(it)));
    let (orders, reports) = (wire()?, wire()?);
    let sound = Sound::new(move |report| {
        if let Err(error) = reports.report(report) {
            debug!(%error, "nobody waits for what plays");
        }
    })?;
    while let Some(order) = orders.next_order()? {
        sound.obey(order)?;
    }
    Ok(())
}
