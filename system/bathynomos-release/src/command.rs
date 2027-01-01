//! Commands and directories, as every tool of the repository runs and makes them.

use std::path::Path;
use std::process::Command;
use std::{fs, io};

use anyhow::{Context, Result, bail};

/// Runs a command to completion with inherited stdio and fails on a non-zero exit status.
pub fn run_command(command: &mut Command) -> Result<()> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command.status().map_err(|err| spawn_error(&program, err))?;
    if !status.success() {
        bail!("`{program}` failed with {status}");
    }
    Ok(())
}

/// Turns a spawn failure into an error that names the missing program.
pub fn spawn_error(program: &str, err: io::Error) -> anyhow::Error {
    if err.kind() == io::ErrorKind::NotFound {
        anyhow::anyhow!("`{program}` was not found in PATH")
    } else {
        anyhow::Error::new(err).context(format!("failed to start `{program}`"))
    }
}

/// Removes `dir` if it exists and creates it again, empty.
pub fn recreate_dir(dir: &Path) -> Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir).with_context(|| format!("failed to remove {}", dir.display()))?;
    }
    fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))
}
