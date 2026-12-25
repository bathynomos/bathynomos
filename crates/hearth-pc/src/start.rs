//! What Hearth tells the engine on its standard input of a game that a store
//! installed: how the store starts it, and whether it has a network.

use std::fs::File;
use std::io::{self, Read as _};
use std::os::fd::AsFd as _;

use anyhow::Context as _;
use rustix::stdio::dup2_stdin;
use serde::Deserialize;

/// How the game starts. A game that came from elsewhere takes no argument, in
/// the directory of its program.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Start {
    pub arguments: Vec<String>,
    /// Where it starts, by its path in the directory of the files.
    pub working_directory: Option<String>,
    pub network: bool,
}

impl Start {
    /// Reads the standard input, which the programs of the game then find empty.
    pub fn read() -> anyhow::Result<Start> {
        let mut told = String::new();
        io::stdin()
            .read_to_string(&mut told)
            .context("cannot read the standard input")?;
        dup2_stdin(File::open("/dev/null")?.as_fd())?;
        if told.is_empty() {
            return Ok(Start::default());
        }
        serde_json::from_str(&told).context("the standard input does not say how to start")
    }
}
