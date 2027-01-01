//! bathynomos-engine-init: the first process of the games of a player engine that
//! has a network.
//!
//! The engine may know nothing of BathynomOS, and must not reach the service that
//! joins networks ([ADR 0083](../../../docs/adr/0083-the-network-of-a-program.md)).
//! This process joins the network of the unit to the console's, hides the
//! service, starts the engine, and keeps the network until the engine ends. As
//! PID 1 of the unit, it passes SIGTERM on to the engine and collects the
//! processes that end.

use std::ffi::OsString;
use std::os::unix::process::ExitStatusExt as _;
use std::process::{Command, ExitCode, ExitStatus};

use anyhow::Context as _;
use bathynomos_engine::unit::init_logging;
use bathynomos_program::layers::Mounts;
use bathynomos_program::{Exit, child, namespace, network};
use calloop::signals::{Signal, Signals};
use calloop::{EventLoop, LoopSignal};
use clap::Parser;
use rustix::io::Errno;
use rustix::process::{self, Pid, WaitOptions, waitpid};

/// What is added to the number of the signal that ended the engine, as shells
/// and `catatonit` do.
const SIGNALLED: i32 = 128;

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// The command line of the engine, program first.
    #[arg(last = true, required = true)]
    command: Vec<OsString>,
}

struct Init {
    engine: Pid,
    /// How the engine ended, once it has.
    status: Option<ExitStatus>,
    signal: LoopSignal,
}

fn main() -> ExitCode {
    init_logging();
    match run(&Cli::parse().command) {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::from(Exit::FAILURE)
        }
    }
}

/// Runs `command`, and returns the status that tells how it ended.
fn run(command: &[OsString]) -> anyhow::Result<u8> {
    let (program, arguments) = command.split_first().context("no engine to start")?;
    let mut event_loop: EventLoop<'static, Init> = EventLoop::try_new()?;
    // Blocked before the wait for the network, so that none is lost.
    let signals = Signals::new(&[Signal::SIGTERM, Signal::SIGCHLD])?;
    // Kept until the engine ends.
    let _network = network::join();
    namespace::enter()?;
    network::hide(&mut Mounts::default())?;
    let engine = child::spawn(Command::new(program).args(arguments))?;
    let mut init = Init {
        engine: Pid::from_child(&engine),
        status: None,
        signal: event_loop.get_signal(),
    };
    event_loop
        .handle()
        .insert_source(signals, |event, (), init| match event.signal() {
            Signal::SIGCHLD => init.reap(),
            _ => init.end(),
        })
        .map_err(|e| e.error)
        .context("cannot wait for the engine")?;
    event_loop
        .run(None, &mut init, |_| {})
        .context("the event loop failed")?;
    let status = init.status.context("the engine ended without a status")?;
    tracing::info!(%status, "the engine ended");
    Ok(exit_status(status))
}

impl Init {
    /// Collects the processes that have ended. The kernel ends those that the
    /// engine leaves, with this one.
    fn reap(&mut self) {
        loop {
            match waitpid(None, WaitOptions::NOHANG) {
                Ok(Some((pid, status))) if pid == self.engine => {
                    self.status = Some(ExitStatus::from_raw(status.as_raw()));
                    self.signal.stop();
                    return;
                }
                Ok(Some(_)) | Err(Errno::INTR) => {}
                Ok(None) | Err(_) => return,
            }
        }
    }

    fn end(&self) {
        if let Err(error) = process::kill_process(self.engine, process::Signal::TERM) {
            tracing::error!(%error, "cannot tell the engine to end");
        }
    }
}

fn exit_status(status: ExitStatus) -> u8 {
    let status = status
        .code()
        .or_else(|| status.signal().map(|signal| SIGNALLED + signal));
    status
        .and_then(|status| u8::try_from(status).ok())
        .unwrap_or(Exit::FAILURE)
}
