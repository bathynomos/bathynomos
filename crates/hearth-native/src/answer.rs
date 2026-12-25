//! One request to the program of a store (`protocols/store.md`), which reads it
//! and answers on the engine's own standard input and output.
//!
//! The service manager may kill the engine at any time, so nothing is left to
//! do at the end.

use std::fs;
use std::path::Path;

use anyhow::Context as _;
use hearth_engine::unit::runtime_directory;
use hearth_program::child::kill_all;
use hearth_program::layers::{Layer, Mounts};
use hearth_program::{Exit, Failure, StatusContext as _, namespace};
use hearth_recipe::{HOME, PROGRAM};

use crate::layers::CACHE;
use crate::{Answer, network, program};

/// Where the program finds what it keeps, and the directory of the request.
const STATE: &str = "/run/hearth/state";
const REQUEST: &str = "/run/hearth/request";

/// The files of the game that the request updates, in the directory of the unit.
const UPDATED: &str = "installed";

/// Where the program finds them, in the directory of the request, which gets what it changes.
const GAME: &str = "game";

pub fn run(answer: &Answer) -> Result<u8, Failure> {
    let recipe = program::read_recipe(&answer.recipe).status(Exit::CONTENT)?;
    let command = recipe
        .answer()
        .context("the recipe is not that of a store")
        .status(Exit::CONTENT)?;
    // Kept until the engine ends.
    let _network = network::join()
        .inspect_err(|error| tracing::error!("no network: {error:#}"))
        .ok();
    namespace::enter().status(Exit::FAILURE)?;
    let mut mounts = Mounts::default();
    mount(&mut mounts, answer).status(Exit::FAILURE)?;

    let mut process = program::process(&command)
        .context("the recipe starts nothing")
        .status(Exit::CONTENT)?;
    let mut first = program::spawn(process.env("HEARTH_STORE_STATE", STATE))?;
    let status = first.wait().status(Exit::FAILURE)?;
    if !status.success() {
        tracing::warn!(%status, "the program of a store failed");
    }
    kill_all().status(Exit::FAILURE)?;
    Ok(0)
}

/// Shows the program its directories, each at its place, and nothing of where
/// they are.
fn mount(mounts: &mut Mounts, answer: &Answer) -> anyhow::Result<()> {
    let content = answer.content_dir.join("content");
    for (source, target) in [
        (&content.join("program"), PROGRAM),
        (&content.join("home"), HOME),
        (&answer.state_dir, STATE),
        (&answer.request_dir, REQUEST),
    ] {
        fs::create_dir_all(target).with_context(|| format!("cannot create {target}"))?;
        mounts.bind(source, Path::new(target))?;
    }
    let updated = runtime_directory()?.join(UPDATED);
    if updated.is_dir() {
        let changes = Layer::in_directory(&answer.request_dir, GAME);
        mounts.overlay(&[&updated], &changes, &Path::new(REQUEST).join(GAME))?;
    }
    fs::create_dir_all(CACHE).with_context(|| format!("cannot create {CACHE}"))?;
    for directory in [
        &answer.content_dir,
        &answer.state_dir,
        &answer.request_dir,
        &runtime_directory()?,
    ] {
        mounts.hide(directory)?;
    }
    let socket = network::socket()?;
    if socket.exists() {
        mounts.bind(Path::new("/dev/null"), &socket)?;
    }
    Ok(())
}
