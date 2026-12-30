//! `cargo xtask test-program`: builds the native test game and app of `tests/program/`, and writes
//! the USB drive that installs each: its recipe, what the recipe downloads, and the player's file
//! of the game. Then writes what offers the program as one of BathynomOS's own apps: a list that
//! an image ships, and a release with a newer one, signed by a key made for the run. And what
//! offers it in a catalogue: the files of its server, and a USB drive with its address. And a USB
//! drive that has it as an engine that the player brings, with a game and the file that it needs.

use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::shell_screens::build_dir;
use crate::update::make_key;
use crate::{recreate_dir, repo_root, run_command, video};
use bathynomos_release::files::gpg;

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
/// The manifest of the engine, and the game that it runs.
const ENGINE_MANIFEST: &str = "engine.toml";
/// The recipe of that engine, but for its download.
const ENGINE_RECIPE: &str = "engine-recipe.toml";
/// Before the player's file by name, as the game is: the scenario takes the last one.
const ENGINE: &str = "engine.bathynomos-engine";
const ENGINE_GAME: &str = "game.htst";

/// The same program as an app, whose recipe asks for no file, but for its id and revision.
const LISTED_APP: &str = "listed-app.toml";
/// Its id among BathynomOS's own apps.
const BATHYNOMOS_APP_ID: &str = "bathynomos-test-program";
/// Where the harness publishes a release in the network of the guest.
const RELEASE: &str = "https://github.com/bathynomos/bathynomos/releases/latest/download";
/// The app and the engine of a catalogue, and where the harness publishes that in the network
/// of the guest.
const CATALOGUE_ID: &str = "test-app";
const CATALOGUE_ENGINE_ID: &str = "test-engine";
const CATALOGUE: &str = "github.com";

/// Who signs the lists of the run.
const SIGNER: &str = "BathynomOS test apps";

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

    let app = output.join("bathynomos-app");
    write_bathynomos_app(&sources, &app)?;
    println!(
        "The test program as an app of BathynomOS: {}",
        app.display()
    );

    let catalogue = output.join("catalogue");
    write_catalogue(&sources, &catalogue)?;
    println!("The test program in a catalogue: {}", catalogue.display());

    let drive = output.join("engine-drive");
    fs::create_dir(&drive)?;
    write_engine(
        &sources.join(ENGINE_MANIFEST),
        &build_dir(&root).join(PROGRAM),
        &drive.join(ENGINE),
    )?;
    for file in [ENGINE_GAME, PLAYERS_FILE] {
        fs::copy(sources.join(file), drive.join(file))?;
    }
    println!("USB drive of the test engine: {}", drive.display());
    Ok(())
}

/// Writes the drive that installs `kind` into `output`.
fn write_drive(kind: &Kind, sources: &Path, output: &Path) -> Result<()> {
    let build_dir = build_dir(&repo_root());
    let drive = output.join(kind.drive);
    fs::create_dir(&drive)?;
    let archive = drive.join(format!("{PROGRAM}.tar.gz"));
    pack(&archive, &[(&build_dir, PROGRAM)])?;

    let recipe = output.join(kind.id);
    fs::create_dir(&recipe)?;
    let program = build_dir.join(PROGRAM);
    write_recipe(
        &fs::read_to_string(sources.join(kind.recipe))?,
        &recipe,
        &format!("https://example.org/{PROGRAM}.tar.gz"),
        &archive,
        fs::metadata(&program)?.len(),
    )?;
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

/// Packs `program` with `manifest` as the engine `path`.
fn write_engine(manifest: &Path, program: &Path, path: &Path) -> Result<()> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut archive = ZipWriter::new(File::create(path)?);
    let entries = [
        (ENGINE_MANIFEST.to_owned(), manifest, 0o644),
        (format!("bin/{PROGRAM}"), program, 0o755),
    ];
    for (name, source, mode) in entries {
        archive.start_file(name, options.unix_permissions(mode))?;
        let mut source =
            File::open(source).with_context(|| format!("failed to read {}", source.display()))?;
        std::io::copy(&mut source, &mut archive)?;
    }
    archive.finish()?;
    Ok(())
}

/// Writes what offers the program as one of BathynomOS's own apps into `output`: in `image`, the
/// list that the image ships, and in `release`, the newer one, whose recipe alone downloads what
/// the release has.
fn write_bathynomos_app(sources: &Path, output: &Path) -> Result<()> {
    let image = output.join("image");
    let release = output.join("release");
    fs::create_dir_all(&release)?;

    let archive = release.join(format!("{PROGRAM}.tar.gz"));
    let unpacked = pack_with_its_file(sources, &archive)?;
    let recipe = fs::read_to_string(sources.join(LISTED_APP))?;
    // GnuPG warns of keys that others can read.
    let keys = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()?;
    make_key(keys.path(), SIGNER)?;
    for (revision, directory, file) in [
        (1, &image, "withdrawn.tar.gz".to_owned()),
        (2, &release, format!("{PROGRAM}.tar.gz")),
    ] {
        let app = output.join(BATHYNOMOS_APP_ID);
        recreate_dir(&app)?;
        write_recipe(
            &format!("id = \"{BATHYNOMOS_APP_ID}\"\nrevision = {revision}\n{recipe}"),
            &app,
            &format!("{RELEASE}/{file}"),
            &archive,
            unpacked,
        )?;
        cargo(&[
            "run",
            "--package",
            "bathynomos-recipe-tool",
            "--",
            "index",
            "--name",
            "BathynomOS",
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
    fs::write(drive.join("test.bathynomos-source"), CATALOGUE)?;

    let archive = server.join(format!("{PROGRAM}.tar.gz"));
    let unpacked = pack_with_its_file(sources, &archive)?;
    let recipe = fs::read_to_string(sources.join(LISTED_APP))?;
    let app = output.join(CATALOGUE_ID);
    fs::create_dir(&app)?;
    write_recipe(
        &format!("id = \"{CATALOGUE_ID}\"\nrevision = 1\n{recipe}"),
        &app,
        &format!("https://{CATALOGUE}/.well-known/bathynomos-recipes/{PROGRAM}.tar.gz"),
        &archive,
        unpacked,
    )?;
    let engine = output.join(CATALOGUE_ENGINE_ID);
    write_engine_recipe(sources, &server, &engine)?;
    cargo(&[
        "run",
        "--package",
        "bathynomos-recipe-tool",
        "--",
        "index",
        "--name",
        "Test catalogue",
        "--output",
        path(&server)?,
        path(&engine)?,
        path(&app)?,
    ])?;
    for recipe in [&app, &engine] {
        fs::remove_dir_all(recipe)?;
    }
    Ok(())
}

/// Writes the recipe of the engine into `recipe`, and what it downloads into `server`.
fn write_engine_recipe(sources: &Path, server: &Path, recipe: &Path) -> Result<()> {
    let program = build_dir(&repo_root()).join(PROGRAM);
    let files = tempfile::tempdir()?;
    let bin = files.path().join("bin");
    fs::create_dir(&bin)?;
    fs::copy(&program, bin.join(PROGRAM))?;
    let archive = server.join(format!("{CATALOGUE_ENGINE_ID}.tar.gz"));
    pack(&archive, &[(files.path(), "bin")])?;

    fs::create_dir(recipe)?;
    fs::copy(sources.join(ENGINE_MANIFEST), recipe.join(ENGINE_MANIFEST))?;
    write_recipe(
        &fs::read_to_string(sources.join(ENGINE_RECIPE))?,
        recipe,
        &format!("https://{CATALOGUE}/.well-known/bathynomos-recipes/{CATALOGUE_ENGINE_ID}.tar.gz"),
        &archive,
        fs::metadata(&program)?.len(),
    )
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
