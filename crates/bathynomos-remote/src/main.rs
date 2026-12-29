//! bathynomos-remote: BathynomOS's engine for the games of a computer
//! ([ADR 0066](../../../docs/adr/0066-games-of-a-computer.md)).
//!
//! One process plays one game of a paired computer. What the computer sends is decoded on the
//! threads that bring it, a thread of its own asks the computer for what takes time, and the
//! main loop shows the newest picture, plays the sound, reads the gamepads and answers
//! `org.bathynomos.Game1`, without ever waiting for the network.

mod app;
mod bit_rate;
mod connection;
mod content;
mod controllers;
mod exit;
mod gamestream;
mod link;
mod painter;
mod plan;
mod reception;
mod screen;
mod source;

use std::path::PathBuf;
use std::process::ExitCode;

use bathynomos_engine::unit::init_logging;
use clap::{ArgAction, Parser};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// The directory of the paired computer.
    #[arg(long, value_name = "DIR")]
    computer: PathBuf,

    /// Let the game make controllers vibrate.
    #[arg(long, action = ArgAction::Set, default_value_t = true, value_name = "BOOL")]
    vibration: bool,

    /// Where the libraries of the picture, the sound and the protocol are.
    #[arg(long, value_name = "DIR", default_value = "/usr/lib/bathynomos")]
    libraries: PathBuf,

    /// The file that names the game.
    #[arg(long, value_name = "PATH")]
    content: PathBuf,
}

fn main() -> ExitCode {
    init_logging();
    let exit = app::run(&Cli::parse()).unwrap_or_else(|failure| {
        tracing::error!("{:#}", failure.error);
        failure.exit
    });
    tracing::info!(?exit, "exiting");
    ExitCode::from(exit.status())
}
