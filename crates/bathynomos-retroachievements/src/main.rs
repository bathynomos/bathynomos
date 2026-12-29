//! bathynomos-retroachievements: what the console does with the service RetroAchievements, in
//! units of their own ([ADR 0090](../../../docs/adr/0090-achievements.md)).
//!
//! - `identify <system> <file>` writes the digest by which the service knows a game, or
//!   nothing when it can have none, or when finding it takes more processor time than its unit
//!   allows. It reads files that anyone may have made, and needs no network.
//! - `talk <directory>` holds one conversation with the service, as
//!   [`talk`](bathynomos_achievements::talk) describes, and writes pictures in the directory.

mod answers;
mod conversation;
mod curl;

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context as _, bail};
use bathynomos_achievements::talk::Task;
use bathynomos_rcheevos::service::Service;
use bathynomos_rcheevos::{Console, digest};
use signal_hook::consts::SIGXCPU;
use signal_hook::flag;
use tracing_subscriber::EnvFilter;

use crate::conversation::Conversation;
use crate::curl::Curl;

const OS_RELEASE: &str = "/usr/lib/os-release";

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(io::stderr)
        .init();
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let arguments: Vec<&OsStr> = arguments.iter().map(AsRef::as_ref).collect();
    match arguments[..] {
        [task, system, file] if task == "identify" => identify(system, Path::new(file)),
        [task, directory] if task == "talk" => talk(Path::new(directory)),
        _ => bail!("usage: identify <system> <file> | talk <directory>"),
    }
}

fn identify(system: &OsStr, file: &Path) -> anyhow::Result<()> {
    // By itself, the signal does nothing to PID 1 of a namespace, which this is in its unit.
    flag::register_conditional_shutdown(SIGXCPU, 0, Arc::new(AtomicBool::new(true)))?;
    if let Some(console) = system.to_str().and_then(Console::of_system)
        && let Some(digest) = digest(console, file)
    {
        println!("{digest}");
    }
    Ok(())
}

fn talk(directory: &Path) -> anyhow::Result<()> {
    let task: Task = serde_json::from_reader(io::stdin().lock()).context("cannot read the task")?;
    let conversation = Conversation {
        service: Service::default(),
        curl: Curl::new(user_agent()),
        directory,
    };
    let mut output = io::stdout().lock();
    conversation.hold(&task, |answer| {
        serde_json::to_writer(&mut output, &answer)?;
        output.write_all(b"\n")?;
        output.flush()
    })?;
    Ok(())
}

/// What the service knows the console by.
fn user_agent() -> String {
    let release = fs::read_to_string(OS_RELEASE).unwrap_or_default();
    release
        .lines()
        .find_map(|line| line.strip_prefix("IMAGE_VERSION="))
        .filter(|version| !version.is_empty())
        .map_or_else(
            || "BathynomOS".to_owned(),
            |version| format!("BathynomOS/{version}"),
        )
}
