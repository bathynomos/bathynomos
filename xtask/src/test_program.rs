//! `cargo xtask test-program`: builds the native test game of `tests/program/`, and writes the
//! USB drive that installs it: its recipe, what the recipe downloads, and the player's file. Then
//! writes the drive that installs it as an app that works with saves, and what offers it as one of
//! Hearth's own apps: a list that an image ships, and a release with a newer one, signed by a key
//! made for the run. And what offers it in a catalogue: the files of its server, and a USB drive
//! with its address.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result};
use sha2::{Digest, Sha256};

use crate::shell_screens::build_dir;
use crate::update::{gpg, make_key};
use crate::{recreate_dir, repo_root, run_command};

const SOURCES: &str = "tests/program";
const OUTPUT_DIR: &str = "out/program";
const PROGRAM: &str = "hearth-test-program";
/// The id of the recipe, which names its directory.
const ID: &str = "test-program";
/// The same for the app that works with the saves of games.
const EXCHANGE_ID: &str = "test-exchange";
const PLAYERS_FILE: &str = "original.dat";

/// The same program as an app, whose recipe asks for no file, but for its id and revision.
const APP: &str = "app.toml";
/// Its id among Hearth's own apps.
const HEARTH_APP_ID: &str = "hearth-test-program";
/// Where the harness publishes a release in the network of the guest.
const RELEASE: &str = "https://github.com/hearth-console/hearth/releases/latest/download";
/// The app of a catalogue, and where the harness publishes that in the network of the guest.
const CATALOGUE_ID: &str = "test-app";
const CATALOGUE: &str = "github.com";

/// Who signs the lists of the run.
const SIGNER: &str = "Hearth test apps";

pub fn run() -> Result<()> {
    let root = repo_root();
    let sources = root.join(SOURCES);
    let output = root.join(OUTPUT_DIR);
    recreate_dir(&output)?;
    cargo(&["build", "--package", PROGRAM])?;

    let drive = output.join("drive");
    write_drive(&sources.join("recipe.toml"), ID, &output, &drive)?;
    fs::copy(sources.join(PLAYERS_FILE), drive.join(PLAYERS_FILE))?;
    println!("USB drive of the test program: {}", drive.display());

    let drive = output.join("game-saves");
    write_drive(&sources.join("exchange.toml"), EXCHANGE_ID, &output, &drive)?;
    println!(
        "USB drive of the app that works with saves: {}",
        drive.display()
    );

    let app = output.join("hearth-app");
    write_hearth_app(&sources, &app)?;
    println!("The test program as an app of Hearth: {}", app.display());

    let catalogue = output.join("catalogue");
    write_catalogue(&sources, &catalogue)?;
    println!("The test program in a catalogue: {}", catalogue.display());
    Ok(())
}

/// Writes into the new directory `drive` the file of `recipe`, whose id is `id`, and the archive
/// with the program that it downloads. `output` holds the recipe meanwhile.
fn write_drive(recipe: &Path, id: &str, output: &Path, drive: &Path) -> Result<()> {
    fs::create_dir(drive)?;
    let build = build_dir(&repo_root());
    let archive = drive.join(format!("{PROGRAM}.tar.gz"));
    pack(&archive, &[(&build, PROGRAM)])?;
    let directory = output.join(id);
    fs::create_dir(&directory)?;
    write_recipe(
        &fs::read_to_string(recipe)?,
        &directory,
        &format!("https://example.org/{PROGRAM}.tar.gz"),
        &archive,
        fs::metadata(build.join(PROGRAM))?.len(),
    )?;
    cargo(&[
        "run",
        "--package",
        "hearth-recipe-tool",
        "--",
        "pack",
        "--output",
        path(drive)?,
        path(&directory)?,
    ])
}

/// Writes what offers the program as one of Hearth's own apps into `output`: in `image`, the
/// list that the image ships, and in `release`, the newer one, whose recipe alone downloads what
/// the release has.
fn write_hearth_app(sources: &Path, output: &Path) -> Result<()> {
    let image = output.join("image");
    let release = output.join("release");
    fs::create_dir_all(&release)?;

    let archive = release.join(format!("{PROGRAM}.tar.gz"));
    let unpacked = pack_with_its_file(sources, &archive)?;
    let recipe = fs::read_to_string(sources.join(APP))?;
    // GnuPG warns of keys that others can read.
    let keys = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()?;
    make_key(keys.path(), SIGNER)?;
    for (revision, directory, file) in [
        (1, &image, "withdrawn.tar.gz".to_owned()),
        (2, &release, format!("{PROGRAM}.tar.gz")),
    ] {
        let app = output.join(HEARTH_APP_ID);
        recreate_dir(&app)?;
        write_recipe(
            &format!("id = \"{HEARTH_APP_ID}\"\nrevision = {revision}\n{recipe}"),
            &app,
            &format!("{RELEASE}/{file}"),
            &archive,
            unpacked,
        )?;
        cargo(&[
            "run",
            "--package",
            "hearth-recipe-tool",
            "--",
            "index",
            "--name",
            "Hearth",
            "--number",
            &revision.to_string(),
            "--output",
            path(directory)?,
            path(&app)?,
        ])?;
        fs::remove_dir_all(&app)?;
        run_command(
            gpg(keys.path())
                .arg("--detach-sign")
                .arg(directory.join("index.toml")),
        )?;
        // gpg names a binary signature `.sig`.
        fs::rename(
            directory.join("index.toml.sig"),
            directory.join("index.toml.gpg"),
        )?;
    }
    fs::write(image.join("address"), RELEASE)?;
    run_command(
        gpg(keys.path())
            .args(["--export", "--output"])
            .arg(image.join("keyring.pgp")),
    )
}

/// Writes what offers the program in a catalogue into `output`: in `server`, what its server has,
/// and in `drive`, the file with its address.
fn write_catalogue(sources: &Path, output: &Path) -> Result<()> {
    let server = output.join("server");
    let drive = output.join("drive");
    for directory in [&server, &drive] {
        fs::create_dir_all(directory)?;
    }
    fs::write(drive.join("test.hearth-source"), CATALOGUE)?;

    let archive = server.join(format!("{PROGRAM}.tar.gz"));
    let unpacked = pack_with_its_file(sources, &archive)?;
    let recipe = fs::read_to_string(sources.join(APP))?;
    let app = output.join(CATALOGUE_ID);
    fs::create_dir(&app)?;
    write_recipe(
        &format!("id = \"{CATALOGUE_ID}\"\nrevision = 1\n{recipe}"),
        &app,
        &format!("https://{CATALOGUE}/.well-known/hearth/{PROGRAM}.tar.gz"),
        &archive,
        unpacked,
    )?;
    cargo(&[
        "run",
        "--package",
        "hearth-recipe-tool",
        "--",
        "index",
        "--name",
        "Test catalogue",
        "--output",
        path(&server)?,
        path(&app)?,
    ])?;
    Ok(fs::remove_dir_all(&app)?)
}

/// Packs the program with the file that it plays from, and returns the bytes that they take
/// unpacked.
fn pack_with_its_file(sources: &Path, archive: &Path) -> Result<u64> {
    let build = build_dir(&repo_root());
    pack(archive, &[(&build, PROGRAM), (sources, PLAYERS_FILE)])?;
    let size = |file: PathBuf| fs::metadata(file).map(|file| file.len());
    Ok(size(build.join(PROGRAM))? + size(sources.join(PLAYERS_FILE))?)
}

/// Packs files, each of a directory, in the archive that a recipe downloads.
fn pack(archive: &Path, files: &[(&Path, &str)]) -> Result<()> {
    let mut tar = Command::new("tar");
    tar.args(["--create", "--gzip", "--file"]).arg(archive);
    for (directory, file) in files {
        tar.arg("--directory").arg(directory).arg(file);
    }
    run_command(&mut tar)
}

/// Writes `recipe` into `directory`, with a download at `url` that is `archive`, whose files
/// take `unpacked` bytes.
fn write_recipe(
    recipe: &str,
    directory: &Path,
    url: &str,
    archive: &Path,
    unpacked: u64,
) -> Result<()> {
    let content = fs::read(archive)?;
    let digest = Sha256::digest(&content);
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let size = content.len();
    let download = format!(
        r#"
[[download]]
url = "{url}"
size = {size}
sha256 = "{digest}"
kind = "tar"
unpacked = {unpacked}
"#
    );
    fs::write(directory.join("recipe.toml"), format!("{recipe}{download}"))?;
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
