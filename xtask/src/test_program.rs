//! `cargo xtask test-program`: builds the native test game and app of `tests/program/`, and
//! writes the USB drive that installs each: its recipe, what the recipe downloads, and the
//! player's file of the game.

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use crate::shell_screens::build_dir;
use crate::{recreate_dir, repo_root, run_command, video};

const SOURCES: &str = "tests/program";
const OUTPUT_DIR: &str = "out/program";
const PROGRAM: &str = "bathynomos-test-program";

/// A recipe of the program, and the drive that installs it.
struct Kind {
    /// The id of the recipe, which names its directory.
    id: &'static str,
    recipe: &'static str,
    drive: &'static str,
}

const GAME: Kind = Kind {
    id: "test-program",
    recipe: "recipe.toml",
    drive: "drive",
};
const APP: Kind = Kind {
    id: "test-app",
    recipe: "app.toml",
    drive: "app-drive",
};

/// A file that the recipe of the game asks the player for.
const PLAYERS_FILE: &str = "original.dat";

pub fn run() -> Result<()> {
    let root = repo_root();
    let sources = root.join(SOURCES);
    let output = root.join(OUTPUT_DIR);
    recreate_dir(&output)?;

    cargo(&["build", "--package", PROGRAM])?;
    for kind in [&GAME, &APP] {
        write_drive(kind, &sources, &output)?;
    }
    fs::copy(
        sources.join(PLAYERS_FILE),
        output.join(GAME.drive).join(PLAYERS_FILE),
    )?;
    fs::write(
        output.join(APP.drive).join(video::DRIVE_FILE),
        video::written(video::DRIVE),
    )?;
    println!("USB drives of the test program: {}", output.display());
    Ok(())
}

/// Writes the drive that installs `kind` into `output`.
fn write_drive(kind: &Kind, sources: &Path, output: &Path) -> Result<()> {
    let build_dir = build_dir(&repo_root());
    let drive = output.join(kind.drive);
    fs::create_dir(&drive)?;
    let archive = drive.join(format!("{PROGRAM}.tar.gz"));
    run_command(
        Command::new("tar")
            .args(["--create", "--gzip", "--file"])
            .arg(&archive)
            .arg("--directory")
            .arg(&build_dir)
            .arg(PROGRAM),
    )?;

    let recipe = output.join(kind.id);
    fs::create_dir(&recipe)?;
    let program = build_dir.join(PROGRAM);
    write_recipe(&sources.join(kind.recipe), &recipe, &program, &archive)?;
    cargo(&[
        "run",
        "--package",
        "bathynomos-recipe-tool",
        "--",
        "pack",
        "--output",
        path(&drive)?,
        path(&recipe)?,
    ])
}

/// Writes the recipe into `directory`, with the download that `archive`, which holds `program`,
/// stands for.
fn write_recipe(source: &Path, directory: &Path, program: &Path, archive: &Path) -> Result<()> {
    let content = fs::read(archive)?;
    let digest = Sha256::digest(&content);
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut recipe =
        fs::read(source).with_context(|| format!("failed to read {}", source.display()))?;
    write!(
        recipe,
        r#"
[[download]]
url = "https://example.org/{PROGRAM}.tar.gz"
size = {}
sha256 = "{digest}"
kind = "tar"
unpacked = {}
"#,
        content.len(),
        fs::metadata(program)?.len()
    )?;
    fs::write(directory.join("recipe.toml"), recipe)?;
    Ok(())
}

fn cargo(arguments: &[&str]) -> Result<()> {
    run_command(
        Command::new(env!("CARGO"))
            .current_dir(repo_root())
            .args([arguments[0], "--locked"])
            .args(&arguments[1..]),
    )
}

fn path(path: &Path) -> Result<&str> {
    path.to_str()
        .context("the repository is not at a UTF-8 path")
}
