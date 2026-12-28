//! bathynomos-pc: BathynomOS's engine for Windows games.
//!
//! One process runs one game with Proton's own launch script, over the layers
//! of [ADR 0037](../../../docs/adr/0037-the-engine-for-windows-games.md). It
//! mounts them, waits until no Windows program is left, and serves
//! `org.bathynomos.Game1` on a peer-to-peer D-Bus socket. The windows, the sound
//! and the controllers are the game's own.

mod app;
mod compositor;
mod crash;
mod display;
mod environment;
mod gpu;
mod installation;
mod layers;
mod progress;
mod proton;
mod registry;

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context as _, ensure};
use bathynomos_engine::levels::GpuPower;
use bathynomos_engine::unit::init_logging;
use bathynomos_program::{Exit, StatusContext as _, exit_code};
use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};

use crate::installation::InstallerKind;

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run a game, as the main process of its unit.
    Run(Run),
    /// Run the installer of a game to its end, and keep what it writes. With a
    /// display, the player sees it and answers it; without one, it runs
    /// unattended.
    Install(Install),
    /// Report the crash of a Windows program to the engine that runs it.
    /// Windows' postmortem debugger, started by Wine in the game's unit.
    ReportCrash {
        /// What Windows tells a debugger: the program and an event to signal.
        #[arg(value_name = "NUMBER")]
        _debugger: Vec<String>,
    },
}

/// What the drivers tell of Vulkan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Vulkan {
    True,
    False,
    Unknown,
}

#[derive(Debug, Args)]
pub struct Run {
    /// Directory of Proton, which holds its script `proton`.
    #[arg(long, value_name = "DIR")]
    proton: PathBuf,

    /// Directory of the player's saves of the game, owned by the engine.
    #[arg(long, value_name = "DIR")]
    save_dir: PathBuf,

    /// Directory of the game's files.
    #[arg(long, value_name = "DIR")]
    content_dir: PathBuf,

    /// Whether that directory is what an installer wrote, rather than the
    /// game's own.
    #[arg(long, action = ArgAction::Set, default_value_t = false, value_name = "BOOL")]
    installed: bool,

    /// Let the game make controllers vibrate.
    #[arg(long, action = ArgAction::Set, default_value_t = true, value_name = "BOOL")]
    vibration: bool,

    /// What the GPU and its driver call themselves, or `unknown`.
    #[arg(long)]
    gpu: String,

    /// Raw power of the GPU, in billions of operations a second, or `unknown`.
    #[arg(long, value_name = "NUMBER")]
    gpu_power: GpuPower,

    /// Power that a pixel of a game takes, in thousands of operations a second.
    #[arg(long, value_name = "NUMBER")]
    pixel_power: u32,

    /// Whether a driver offers Vulkan 1.1, or `unknown`.
    #[arg(long, value_enum)]
    vulkan: Vulkan,

    /// The Windows program to start, or a shortcut to one, in the directory of the game's files.
    content: PathBuf,
}

#[derive(Debug, Args)]
pub struct Install {
    /// Directory of Proton, which holds its script `proton`.
    #[arg(long, value_name = "DIR")]
    proton: PathBuf,

    /// What the installer was made with.
    #[arg(long, value_enum)]
    kind: InstallerKind,

    /// Directory in which `setup` is created, with everything the installer
    /// writes.
    #[arg(long, value_name = "DIR")]
    staging_dir: PathBuf,

    /// Directory of what the installers of a game wrote, which this one
    /// updates or adds to.
    #[arg(long, value_name = "DIR")]
    content_dir: Option<PathBuf>,

    /// The installer, in a directory that holds its other files and nothing
    /// else.
    installer: PathBuf,
}

fn main() -> ExitCode {
    init_logging();
    exit_code(match Cli::parse().command {
        Command::Run(run) => check_program(&run)
            .status(Exit::CONTENT)
            .and_then(|()| app::run(&run))
            .map(Exit::status),
        Command::Install(install) => installation::run(&install),
        Command::ReportCrash { .. } => crash::report().status(Exit::FAILURE).map(|()| 0),
    })
}

/// The header of a DOS program, which every Windows one starts with.
const PROGRAM: &[u8] = b"MZ";

/// The size and the class that start every shortcut of Windows.
const SHORTCUT: &[u8] = &[
    0x4c, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46,
];

/// What is started is a Windows program, or a shortcut to one.
fn check_program(run: &Run) -> anyhow::Result<()> {
    ensure!(
        run.content.starts_with(&run.content_dir),
        "{} is not in {}",
        run.content.display(),
        run.content_dir.display()
    );
    let read = |path: &Path| {
        let mut start = Vec::new();
        File::open(path)?
            .take(SHORTCUT.len() as u64)
            .read_to_end(&mut start)?;
        std::io::Result::Ok(start)
    };
    let start =
        read(&run.content).with_context(|| format!("cannot read {}", run.content.display()))?;
    ensure!(
        start.starts_with(PROGRAM) || start == SHORTCUT,
        "{} is neither a Windows program nor a shortcut",
        run.content.display()
    );
    Ok(())
}
