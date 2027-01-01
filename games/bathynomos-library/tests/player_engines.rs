//! Installing, supplying and removing the engines that the player brings.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write as _;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::slice;

use bathynomos_games::{Engine, Engines, GameId, PlayerEngine, PlayerEngines, SystemId};
use bathynomos_library::{
    Carrier, DriveContents, ENGINE_EXTENSION, EngineFiles, FetchFailed, Fetcher, FoundEngine,
    GameTypes, ImportEnd, Interrupt, Interruption, Library, NotInstalled, Place as GamesPlace,
    Reason, Transfer, TransferId, TransferRequest, game_types, known_extensions,
};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

mod tar;
use tar::{Tar, tar};

type Boxed = Box<dyn std::error::Error>;
type TestResult = Result<(), Boxed>;

const MANIFEST: &str = r#"
format = 1
id = "example-runner"
name = "Example Runner"
control = "none"
import_dir = "user/files"
systems = ["x-example"]
exec = ["{engine_dir}/bin/runner", "{content}"]

[system.x-example]
name = "Example System"
extensions = ["exa"]
"#;

/// The recipe of the engine, but for its downloads.
const RECIPE: &str = r#"
format = 1
id = "example-runner"
revision = 1
type = "engine"
title = "Example Runner"
version = "1.0"
licence = "MIT"
sources = "https://example.org/runner"
build = "official"
processors = ["x86_64", "aarch64"]
"#;

/// A console, and a drive.
struct Place {
    dir: TempDir,
    library: Library,
    shipped: Engines,
}

impl Place {
    fn new() -> Result<Self, Boxed> {
        let dir = tempfile::tempdir()?;
        let manifests = dir.path().join("shipped");
        fs::create_dir(&manifests)?;
        fs::create_dir(dir.path().join("drive"))?;
        fs::write(
            manifests.join("shipped-engine.toml"),
            "systems = [\"gba\"]\nexec = [\"/usr/bin/shipped\", \"{content}\"]\n",
        )?;
        let library = Library::open(dir.path(), &dir.path().join("catalog"), Path::new("disc"))?
            .with_unpacker(Tar);
        Ok(Self {
            shipped: Engines::load(&manifests)?,
            library,
            dir,
        })
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn write(&self, name: &str, entries: &[(&str, &str, u32)]) -> TestResult {
        let path = self
            .path("drive")
            .join(name)
            .with_extension(ENGINE_EXTENSION);
        write_archive(&path, entries)
    }

    /// Puts on the drive the recipe of an engine that downloads `archive`, with what `keys`
    /// says of it.
    fn write_recipe(
        &self,
        archive: &[u8],
        keys: &str,
        entries: &[(&str, &str, u32)],
    ) -> TestResult {
        let digest: String = Sha256::digest(archive)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let recipe = format!(
            "{RECIPE}[[download]]\nurl = \"https://example.org/runner.zip\"\nsize = {}\n\
             sha256 = \"{digest}\"\n{keys}\n",
            archive.len()
        );
        fs::write(self.path("drive/runner.zip"), archive)?;
        let entries: Vec<_> = [("recipe.toml", recipe.as_str(), 0o644)]
            .into_iter()
            .chain(entries.iter().copied())
            .collect();
        write_archive(&self.path("drive/runner.bathynomos-recipe"), &entries)
    }

    /// Has the console download what the server has.
    fn with_server(self, server: Server) -> Self {
        Self {
            library: self.library.with_fetcher(server),
            ..self
        }
    }

    /// Asks for the transfer that downloads the one engine of the drive as from a catalogue.
    fn ask_to_download(&self, replaced: &[TransferId]) -> Result<Transfer, Boxed> {
        let found = self.found()?.pop().ok_or("no engine")?;
        let sizes = found.download_sizes();
        let request = TransferRequest {
            title: "Example Runner".to_owned(),
            cover: None,
            origin: "Example recipes".to_owned(),
            subject: String::new(),
            carrier: Carrier::Network,
            resumable: true,
            place: GamesPlace::Console,
            size: sizes.copied,
            room: sizes.room,
            hold: None,
        };
        let library = &self.library;
        let asked = library.add_engine_download(&request, replaced, &found);
        Ok(asked.map_err(|end| format!("{end:?}"))?.ok_or("no room")?)
    }

    /// Runs the transfer. Gives what the run told of the bytes there.
    fn run(&self, transfer: &Transfer) -> Result<(Result<(), NotInstalled>, Vec<u64>), Boxed> {
        let kept = self.library.kept_engine(transfer);
        let mut found = kept.map_err(|end| format!("{end:?}"))?;
        let mut told = Vec::new();
        let interrupt = Interrupt::new();
        let downloaded = self
            .library
            .download_engine(transfer, &mut found, &interrupt, |there| told.push(there));
        let installed = downloaded.and_then(|()| {
            self.library
                .install_engine(&found, &self.shipped, &interrupt, |_, _| {})
        });
        Ok((installed, told))
    }

    fn found(&self) -> Result<Vec<FoundEngine>, Boxed> {
        let contents = self.scan(&GameTypes::known(&[]))?;
        assert!(contents.games.is_empty() && contents.refused.is_empty());
        Ok(contents.engines)
    }

    fn scan(&self, types: &GameTypes) -> Result<DriveContents, Boxed> {
        let interrupt = Interrupt::new();
        let scanned = self
            .library
            .scan(&[self.path("drive")], types, &interrupt, |_| {})?;
        Ok(scanned.ok_or("the scan was interrupted")?)
    }

    /// Why the one engine of the drive is refused.
    fn refusal(&self) -> Result<Option<Reason>, Boxed> {
        let [found] = &self.found()?[..] else {
            return Err("expected one engine".into());
        };
        Ok(found.engine.as_ref().err().copied())
    }

    /// Installs the one engine of the drive.
    fn install(&self, interrupt: &Interrupt) -> Result<Result<Engine, NotInstalled>, Boxed> {
        let found = self.found()?.pop().ok_or("no engine")?;
        let installed = self
            .library
            .install_engine(&found, &self.shipped, interrupt, |_, _| {});
        let engine = found.engine.map_err(|reason| format!("{reason:?}"))?;
        assert_eq!(fs::read_dir(self.path("library/incoming"))?.count(), 0);
        Ok(installed.map(|()| engine))
    }

    /// The ids of the engines that load.
    fn loaded(&self) -> Result<Vec<String>, Boxed> {
        let engines = self.load()?;
        let ids = engines
            .engines()
            .iter()
            .map(|engine| engine.id().to_owned());
        Ok(ids.collect())
    }

    fn load(&self) -> Result<PlayerEngines, Boxed> {
        let dirs = self.library.engine_dirs();
        let engines = PlayerEngines::load(
            &dirs,
            &self.shipped,
            &known_extensions(),
            HashMap::new(),
            None,
        )?;
        assert!(engines.refused().is_empty());
        Ok(engines)
    }

    fn import(&self, engine: &Engine, names: &[&str]) -> Result<EngineFiles, Boxed> {
        let files: Vec<_> = names
            .iter()
            .map(|name| self.path("drive").join(name))
            .collect();
        let interrupt = Interrupt::new();
        Ok(self
            .library
            .import_engine_files(player(engine)?, &files, &interrupt, |_, _| {}))
    }
}

/// Serves one file, and loses the connection the first time at its middle.
struct Server(Vec<u8>);

impl Fetcher for Server {
    fn fetch(
        &self,
        _url: &str,
        file: &Path,
        limit: u64,
        progress: &mut dyn FnMut(u64),
        _is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), FetchFailed> {
        assert_eq!(self.0.len() as u64, limit);
        let is_new = !file.exists();
        let end = self.0.len() / if is_new { 2 } else { 1 };
        fs::write(file, &self.0[..end]).map_err(|_| FetchFailed::Failed)?;
        progress(end as u64);
        if is_new {
            return Err(FetchFailed::Unreachable);
        }
        Ok(())
    }
}

fn write_archive(path: &Path, entries: &[(&str, &str, u32)]) -> TestResult {
    let mut archive = ZipWriter::new(File::create(path)?);
    for (path, content, mode) in entries {
        let options = SimpleFileOptions::default().unix_permissions(*mode);
        archive.start_file(*path, options)?;
        archive.write_all(content.as_bytes())?;
    }
    archive.finish()?;
    Ok(())
}

fn player(engine: &Engine) -> Result<&PlayerEngine, Boxed> {
    Ok(engine.player().ok_or("not an engine of the player")?)
}

fn mode(path: &Path) -> Result<u32, Boxed> {
    Ok(fs::metadata(path)?.permissions().mode() & 0o777)
}

const RUNNER: (&str, &str, u32) = ("bin/runner", "first", 0o700);

#[test]
fn an_engine_is_installed_then_replaced() -> TestResult {
    let place = Place::new()?;
    place.write(
        "a file",
        &[
            ("engine.toml", MANIFEST, 0o600),
            RUNNER,
            ("lib/old", "old", 0o666),
        ],
    )?;
    assert_eq!(
        place
            .install(&Interrupt::new())?
            .map_err(|_| "failed")?
            .id(),
        "example-runner"
    );
    let engine = place.path("engines/example-runner");
    assert_eq!(fs::read_to_string(engine.join("bin/runner"))?, "first");
    assert_eq!(mode(&engine)?, 0o755);
    assert_eq!(mode(&engine.join("bin/runner"))?, 0o755);
    assert_eq!(mode(&engine.join("lib/old"))?, 0o644);
    assert_eq!(place.loaded()?, ["example-runner"]);

    let data = place.path("engine-data/example-runner");
    fs::create_dir_all(&data)?;
    fs::write(data.join("state"), "kept")?;
    let next = ("bin/runner", "second", 0o755);
    place.write("a file", &[("engine.toml", MANIFEST, 0o600), next])?;
    assert!(place.install(&Interrupt::new())?.is_ok());
    assert_eq!(fs::read_to_string(engine.join("bin/runner"))?, "second");
    assert!(!engine.join("lib").exists());
    assert_eq!(fs::read_to_string(data.join("state"))?, "kept");
    Ok(())
}

#[test]
fn an_archive_that_cannot_be_installed_is_refused_with_its_reason() -> TestResult {
    let place = Place::new()?;
    let newer = MANIFEST.replace("format = 1", "format = 2");
    let taken = MANIFEST.replace("\"exa\"", "\"gba\"");
    let manifest = ("engine.toml", MANIFEST, 0o644);
    for (entries, reason) in [
        (&[RUNNER][..], Reason::Damaged),
        (
            &[("engine.toml", &newer, 0o644), RUNNER],
            Reason::NeedsNewerBathynomos,
        ),
        (
            &[("engine.toml", &taken, 0o644), RUNNER],
            Reason::NotRecognised,
        ),
        (&[manifest], Reason::NotRecognised),
        (
            &[manifest, ("bin/runner", "", 0o644)],
            Reason::NotRecognised,
        ),
        (
            &[manifest, RUNNER, ("BIN/other", "", 0o644)],
            Reason::Damaged,
        ),
        (
            &[manifest, RUNNER, ("../other", "", 0o644)],
            Reason::Damaged,
        ),
    ] {
        place.write("engine", entries)?;
        assert_eq!(place.refusal()?, Some(reason), "{entries:?}");
    }
    Ok(())
}

#[test]
fn a_link_in_an_archive_is_refused() -> TestResult {
    let place = Place::new()?;
    let path = place.path("drive/engine").with_extension(ENGINE_EXTENSION);
    let mut archive = ZipWriter::new(File::create(path)?);
    let options = SimpleFileOptions::default().unix_permissions(0o755);
    archive.start_file("engine.toml", options)?;
    archive.write_all(MANIFEST.as_bytes())?;
    archive.start_file("bin/runner", options)?;
    archive.add_symlink("lib", "/etc", options)?;
    archive.finish()?;
    assert_eq!(place.refusal()?, Some(Reason::Damaged));
    Ok(())
}

#[test]
fn a_name_that_is_not_utf_8_is_refused() -> TestResult {
    let place = Place::new()?;
    let library = ("lib/a-name", "", 0o644);
    place.write(
        "engine",
        &[("engine.toml", MANIFEST, 0o644), RUNNER, library],
    )?;
    assert_eq!(place.refusal()?, None);
    let path = place.path("drive/engine").with_extension(ENGINE_EXTENSION);
    let mut bytes = fs::read(&path)?;
    while let Some(at) = bytes.windows(6).position(|window| window == b"a-name") {
        bytes[at] = 0xff;
    }
    fs::write(&path, bytes)?;
    assert_eq!(place.refusal()?, Some(Reason::Damaged));
    Ok(())
}

#[test]
fn files_after_the_drive_went_are_not_blamed() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    let engine = place.install(&Interrupt::new())?.map_err(|_| "failed")?;
    fs::write(place.path("drive/one"), "one")?;
    let report = place.import(&engine, &["one", "gone", "gone too"])?;
    assert_eq!(
        report.end,
        ImportEnd::Interrupted(Interruption::DriveRemoved)
    );
    assert_eq!((report.copied, report.not_copied.len()), (1, 0));
    Ok(())
}

#[test]
fn a_damaged_file_leaves_the_engine_already_installed() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    assert!(place.install(&Interrupt::new())?.is_ok());

    let path = place.path("drive/engine").with_extension(ENGINE_EXTENSION);
    let mut archive = ZipWriter::new(File::create(&path)?);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .unix_permissions(0o755);
    archive.start_file("engine.toml", options)?;
    archive.write_all(MANIFEST.as_bytes())?;
    archive.start_file("bin/runner", options)?;
    archive.write_all(b"the content")?;
    archive.finish()?;
    let mut bytes = fs::read(&path)?;
    let content = b"the content";
    let at = bytes
        .windows(content.len())
        .position(|window| window == content)
        .ok_or("the content is not stored")?;
    bytes[at] ^= 1;
    fs::write(&path, bytes)?;

    let installed = place.install(&Interrupt::new())?;
    assert!(matches!(
        installed,
        Err(NotInstalled::Failed(Reason::Damaged))
    ));
    let runner = place.path("engines/example-runner/bin/runner");
    assert_eq!(fs::read_to_string(runner)?, "first");
    Ok(())
}

#[test]
fn an_engine_of_bathynomos_is_not_replaced() -> TestResult {
    let place = Place::new()?;
    let manifest = MANIFEST.replace("example-runner", "shipped-engine");
    place.write("engine", &[("engine.toml", &manifest, 0o644), RUNNER])?;
    let installed = place.install(&Interrupt::new())?;
    assert!(matches!(
        installed,
        Err(NotInstalled::Failed(Reason::NotRecognised))
    ));
    assert!(place.loaded()?.is_empty());
    Ok(())
}

#[test]
fn an_installation_that_is_stopped_leaves_nothing() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    let interrupt = Interrupt::new();
    interrupt.stop();
    let installed = place.install(&interrupt)?;
    assert!(matches!(
        installed,
        Err(NotInstalled::Interrupted(Interruption::Stopped))
    ));

    let at_the_end = Interrupt::new();
    let found = place.found()?.pop().ok_or("no engine")?;
    let progress = |copied, total| {
        if copied == total {
            at_the_end.stop();
        }
    };
    let installed = place
        .library
        .install_engine(&found, &place.shipped, &at_the_end, progress);
    assert!(matches!(
        installed,
        Err(NotInstalled::Interrupted(Interruption::Stopped))
    ));
    assert!(place.loaded()?.is_empty());
    Ok(())
}

#[test]
fn the_player_s_files_go_where_the_engine_wants_them() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    let engine = place.install(&Interrupt::new())?.map_err(|_| "failed")?;
    for name in ["one", "two", "directory", "link"] {
        fs::write(place.path("drive").join(name), name)?;
    }
    fs::create_dir(place.path("drive/folder"))?;
    symlink(place.path("outside"), place.path("drive/shortcut"))?;
    let directory = place.path("engine-data/example-runner/user/files");
    fs::create_dir_all(directory.join("directory"))?;
    fs::write(directory.join("one"), "earlier")?;
    fs::write(place.path("outside"), "untouched")?;
    symlink(place.path("outside"), directory.join("link"))?;

    let report = place.import(
        &engine,
        &["one", "two", "directory", "link", "folder", "shortcut"],
    )?;
    assert_eq!(report.copied, 2);
    assert_eq!(report.end, ImportEnd::Completed);
    let reasons: Vec<_> = report.not_copied.iter().map(|file| file.reason).collect();
    assert_eq!(
        reasons,
        [
            Reason::NotCopied,
            Reason::NotCopied,
            Reason::NotRecognised,
            Reason::NotRecognised
        ]
    );
    assert!(!directory.join("shortcut").exists());
    assert_eq!(fs::read_to_string(directory.join("one"))?, "one");
    assert_eq!(fs::read_to_string(directory.join("two"))?, "two");
    assert_eq!(fs::read_to_string(place.path("outside"))?, "untouched");
    Ok(())
}

#[test]
fn a_file_without_room_is_left_out_and_the_others_are_copied() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    let engine = place.install(&Interrupt::new())?.map_err(|_| "failed")?;
    fs::write(place.path("drive/one"), "one")?;
    File::create(place.path("drive/huge"))?.set_len(1 << 43)?;
    fs::write(place.path("drive/two"), "two")?;
    let report = place.import(&engine, &["one", "huge", "two"])?;
    assert_eq!((report.end, report.copied), (ImportEnd::Completed, 2));
    let left: Vec<_> = report.not_copied.iter().map(|file| file.reason).collect();
    assert_eq!(left, [Reason::NotEnoughSpace]);
    Ok(())
}

#[test]
fn files_do_not_follow_a_link_that_the_engine_left() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    let engine = place.install(&Interrupt::new())?.map_err(|_| "failed")?;
    fs::write(place.path("drive/one"), "one")?;
    let data = place.path("engine-data/example-runner");
    fs::create_dir_all(&data)?;
    fs::create_dir_all(place.path("outside/files"))?;
    symlink(place.path("outside"), data.join("user"))?;
    let report = place.import(&engine, &["one"])?;
    assert_eq!((report.copied, report.not_copied.len()), (0, 1));
    assert_eq!(fs::read_dir(place.path("outside/files"))?.count(), 0);
    Ok(())
}

#[test]
fn an_engine_is_removed_with_what_it_keeps() -> TestResult {
    let place = Place::new()?;
    let cache = place.path("cache/example-runner");
    let data = place.path("engine-data/example-runner");
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    assert!(place.install(&Interrupt::new())?.is_ok());
    let installed = place.library.engine_size("example-runner")?;
    fs::create_dir_all(&cache)?;
    fs::create_dir_all(&data)?;
    fs::write(data.join("kept"), [1; 9000])?;
    assert!(place.library.engine_size("example-runner")? >= installed + 9000);
    let profile = place.library.create_profile("fox")?.id;
    let game = GameId::of_recipe("example-quest");
    let save = place
        .library
        .create_save_dir(&profile, &game, Some("example-runner"))?
        .ok_or("no such profile")?
        .join("slot");
    fs::write(&save, "a save")?;

    for _ in 0..2 {
        place.library.remove_engine("example-runner", &cache)?;
        assert!(place.loaded()?.is_empty());
        assert!(!cache.exists() && !data.exists());
        assert_eq!(fs::read(&save)?, b"a save");
        assert_eq!(fs::read_dir(place.path("library/incoming"))?.count(), 0);
        assert_eq!(place.library.engine_size("example-runner")?, 0);
    }
    Ok(())
}

#[test]
fn what_a_removal_cut_short_left_goes_at_the_next_start() -> TestResult {
    let place = Place::new()?;
    let data = place.path("engine-data");
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    assert!(place.install(&Interrupt::new())?.is_ok());
    fs::create_dir_all(data.join("example-runner"))?;
    fs::create_dir_all(data.join("gone-runner"))?;
    fs::write(data.join("gone-runner/kept"), "kept")?;
    // Power went once the engine had left where the engines are.
    fs::create_dir_all(place.path("library/incoming/removed-engine"))?;

    place.library.clear_leftovers()?;
    assert!(!data.join("gone-runner").exists());
    assert!(data.join("example-runner").exists(), "its engine is there");
    assert_eq!(fs::read_dir(place.path("library/incoming"))?.count(), 0);
    assert_eq!(place.loaded()?, ["example-runner"]);
    Ok(())
}

#[test]
fn the_games_of_a_declared_system_are_imported_while_its_engine_is_loaded() -> TestResult {
    let place = Place::new()?;
    place.write("engine", &[("engine.toml", MANIFEST, 0o644), RUNNER])?;
    assert!(place.install(&Interrupt::new())?.is_ok());
    fs::write(place.path("drive/Example Quest.EXA"), "a game")?;
    let mut archive = ZipWriter::new(File::create(place.path("drive/games.zip"))?);
    archive.start_file("Example Race.exa", SimpleFileOptions::default())?;
    archive.write_all(b"another game")?;
    archive.finish()?;
    let mut package = ZipWriter::new(File::create(place.path("drive/packed.bathynomos"))?);
    package.start_file("bathynomos.toml", SimpleFileOptions::default())?;
    package.write_all(
        b"format = 1\ntitle = \"Example Tale\"\nsystem = \"x-example\"\ngame = \"a.exa\"\n",
    )?;
    package.start_file("a.exa", SimpleFileOptions::default())?;
    package.write_all(b"a third game")?;
    package.finish()?;

    assert!(place.scan(&game_types(&place.shipped))?.games.is_empty());

    let engines = place.shipped.clone().with_player_engines(place.load()?);
    let types = game_types(&engines);
    assert_eq!(types.extensions(), ["gba", "exa"]);
    let contents = place.scan(&types)?;
    let report = place.library.import(
        &contents.games,
        GamesPlace::Console,
        &Interrupt::new(),
        |_| {},
    );
    assert_eq!((report.imported.len(), report.not_imported.len()), (3, 0));
    let games = place.library.games()?;
    let system = "x-example".parse()?;
    assert!(games.iter().all(|game| game.system == system));
    let mut titles: Vec<_> = games.iter().map(|game| game.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Example Quest", "Example Race", "Example Tale"]);
    assert!(
        place
            .scan(&types)?
            .games
            .iter()
            .all(|game| game.already_on_console())
    );
    Ok(())
}

const KEYS: &str = "kind = \"tar\"\nunpacked = 100\nroot = \"runner-1.0\"";
const ENGINE_TOML: (&str, &str, u32) = ("engine.toml", MANIFEST, 0o755);

/// What the project of the engine publishes: its program, or a file that is none.
fn runner(mode: u32) -> Result<Vec<u8>, Boxed> {
    tar(|root| {
        let release = root.join("runner-1.0");
        fs::create_dir_all(release.join("bin"))?;
        fs::write(release.join("bin/runner-1"), "download")?;
        fs::set_permissions(
            release.join("bin/runner-1"),
            fs::Permissions::from_mode(mode),
        )?;
        symlink("runner-1", release.join("bin/runner"))?;
        fs::write(release.join("engine.toml"), "download")?;
        fs::write(release.join("settings"), "download")
    })
}

#[test]
fn an_engine_is_put_together_from_its_recipe_then_replaced() -> TestResult {
    let place = Place::new()?;
    let settings = ("program/settings", "recipe", 0o600);
    let old = ("program/work/old", "recipe", 0o600);
    place.write_recipe(&runner(0o700)?, KEYS, &[ENGINE_TOML, settings, old])?;
    let [found] = &place.found()?[..] else {
        return Err("expected one engine".into());
    };
    assert_eq!(
        found.size,
        fs::metadata(place.path("drive/runner.zip"))?.len()
    );
    assert_eq!(found.lacks_download(), None);

    let installed = place.install(&Interrupt::new())?;
    assert_eq!(
        installed.map_err(|end| format!("{end:?}"))?.id(),
        "example-runner"
    );
    let engine = place.path("engines/example-runner");
    for (path, text, bits) in [
        ("bin/runner", "download", 0o755),
        ("settings", "recipe", 0o644),
        ("work/old", "recipe", 0o644),
        ("engine.toml", MANIFEST, 0o644),
    ] {
        assert_eq!(fs::read_to_string(engine.join(path))?, text, "{path}");
        assert_eq!(mode(&engine.join(path))?, bits, "{path}");
    }
    assert_eq!(mode(&engine)?, 0o755);
    assert_eq!(fs::read_dir(&engine)?.count(), 4);
    assert_eq!(place.loaded()?, ["example-runner"]);

    let data = place.path("engine-data/example-runner");
    fs::create_dir_all(&data)?;
    fs::write(data.join("state"), "kept")?;
    place.write_recipe(&runner(0o700)?, KEYS, &[ENGINE_TOML])?;
    assert!(place.install(&Interrupt::new())?.is_ok());
    assert!(!engine.join("work").exists());
    assert_eq!(fs::read_to_string(engine.join("settings"))?, "download");
    assert_eq!(fs::read_to_string(data.join("state"))?, "kept");
    Ok(())
}

#[test]
fn an_engine_is_put_together_from_the_downloads_for_its_console() -> TestResult {
    let place = Place::new()?;
    let (here, elsewhere) = if cfg!(target_arch = "aarch64") {
        ("aarch64", "x86_64")
    } else {
        ("x86_64", "aarch64")
    };
    let keys = format!(
        "{KEYS}\nprocessor = \"{here}\"\n\n[[download]]\n\
         url = \"https://example.org/elsewhere\"\nsize = 1\nsha256 = \"{}\"\n\
         kind = \"file\"\nname = \"elsewhere\"\nprocessor = \"{elsewhere}\"",
        "0".repeat(64)
    );
    place.write_recipe(&runner(0o700)?, &keys, &[ENGINE_TOML])?;
    let installed = place.install(&Interrupt::new())?;
    installed.map_err(|end| format!("{end:?}"))?;
    assert_eq!(place.loaded()?, ["example-runner"]);
    Ok(())
}

#[test]
fn an_engine_is_downloaded_from_where_it_stopped_with_the_recipe_that_was_asked() -> TestResult {
    let archive = runner(0o700)?;
    let (half, whole) = (archive.len() as u64 / 2, archive.len() as u64);
    let place = Place::new()?.with_server(Server(archive.clone()));
    place.write_recipe(&archive, KEYS, &[ENGINE_TOML])?;
    let first = place.ask_to_download(&[])?;
    let (cut, told) = place.run(&first)?;
    assert!(matches!(
        cut,
        Err(NotInstalled::NotDownloaded(FetchFailed::Unreachable))
    ));
    assert_eq!(told, [0, half]);
    assert!(!place.path("engines/example-runner").exists());

    // What was downloaded serves the transfer that takes its place.
    let transfer = place.ask_to_download(&[first.id])?;
    assert_eq!(place.library.transfers()?, slice::from_ref(&transfer));
    fs::remove_dir_all(place.path("drive"))?;
    let (installed, told) = place.run(&transfer)?;
    installed.map_err(|end| format!("{end:?}"))?;
    assert_eq!(told, [half, whole, whole]);
    assert_eq!(place.loaded()?, ["example-runner"]);

    // A power cut may come before the list loses it.
    assert!(place.run(&transfer)?.0.is_ok());
    place.library.remove_transfer(transfer.id)?;
    assert_eq!(fs::read_dir(place.path("library/transfers"))?.count(), 0);
    Ok(())
}

#[test]
fn an_engine_that_takes_the_games_of_one_that_came_meanwhile_is_not_installed() -> TestResult {
    let archive = runner(0o700)?;
    let place = Place::new()?.with_server(Server(archive.clone()));
    place.write_recipe(&archive, KEYS, &[ENGINE_TOML])?;
    let transfer = place.ask_to_download(&[])?;
    let other = place.path("engines/other-runner");
    fs::create_dir_all(&other)?;
    let manifest = MANIFEST
        .replace("example-runner", "other-runner")
        .replace("Example Runner", "Other Runner");
    fs::write(other.join("engine.toml"), manifest)?;
    // The server cuts the first download.
    place.run(&transfer)?.0.err().ok_or("it was not cut")?;
    let (installed, _) = place.run(&transfer)?;
    assert!(matches!(installed, Err(NotInstalled::TakesGamesOf(name)) if name == "Other Runner"));
    assert_eq!(place.loaded()?, ["other-runner"]);
    Ok(())
}

#[test]
fn a_recipe_of_an_engine_that_breaks_the_format_is_refused_among_the_engines() -> TestResult {
    let place = Place::new()?;
    let replaced = |from, to| MANIFEST.replace(from, to);
    let newer = replaced("format = 1", "format = 2");
    let newer = newer.as_str();
    let other_id = replaced("example-runner", "other-runner");
    let other_name = replaced("Example Runner", "Other Runner");
    let program = ("program/file", "", 0o644);
    for (entries, reason) in [
        (&[][..], Reason::NotRecognised),
        (
            &[("engine.toml", newer, 0o644)],
            Reason::NeedsNewerBathynomos,
        ),
        (&[("engine.toml", &other_id, 0o644)], Reason::NotRecognised),
        (
            &[("engine.toml", &other_name, 0o644)],
            Reason::NotRecognised,
        ),
        (
            &[ENGINE_TOML, ("home/settings", "", 0o644)],
            Reason::NotRecognised,
        ),
        (
            &[ENGINE_TOML, ("cover.png", "", 0o644)],
            Reason::NotRecognised,
        ),
        (
            &[ENGINE_TOML, ("program/Engine.toml", "", 0o644)],
            Reason::NotRecognised,
        ),
        (
            &[ENGINE_TOML, program, ("program/FILE", "", 0o644)],
            Reason::NotRecognised,
        ),
        (
            &[ENGINE_TOML, ("program/../file", "", 0o644)],
            Reason::NotRecognised,
        ),
    ] {
        place.write_recipe(&runner(0o755)?, KEYS, entries)?;
        assert_eq!(place.refusal()?, Some(reason), "{entries:?}");
    }

    let download = format!(
        "[[download]]\nurl = \"https://example.org/a\"\nsize = 1\nsha256 = \"{}\"\n\
         kind = \"file\"\nname = \"a\"\n",
        "0".repeat(64)
    );
    let elsewhere = if cfg!(target_arch = "aarch64") {
        "[\"x86_64\"]"
    } else {
        "[\"aarch64\"]"
    };
    let of_bathynomos = replaced("example-runner", "bathynomos-runner");
    for (from, to, manifest, reason) in [
        (
            "format = 1",
            "format = 3",
            MANIFEST,
            Reason::NeedsNewerBathynomos,
        ),
        (
            "revision = 1",
            "network = true",
            MANIFEST,
            Reason::NotRecognised,
        ),
        (
            "example-runner",
            "bathynomos-runner",
            &of_bathynomos,
            Reason::NotRecognised,
        ),
        (
            "[\"x86_64\", \"aarch64\"]",
            elsewhere,
            MANIFEST,
            Reason::NotForThisConsole,
        ),
    ] {
        let recipe = RECIPE.replace(from, to) + &download;
        write_archive(
            &place.path("drive/runner.bathynomos-recipe"),
            &[
                ("recipe.toml", &recipe, 0o644),
                ("engine.toml", manifest, 0o644),
            ],
        )?;
        assert_eq!(place.refusal()?, Some(reason), "{to}");
    }
    Ok(())
}

#[test]
fn a_recipe_of_an_engine_whose_downloads_are_wrong_leaves_nothing() -> TestResult {
    let place = Place::new()?;
    let archive = runner(0o755)?;
    let download = place.path("drive/runner.zip");
    let end = |archive: &[u8], keys: &str| -> Result<NotInstalled, Boxed> {
        place.write_recipe(archive, keys, &[ENGINE_TOML])?;
        Ok(place.install(&Interrupt::new())?.err().ok_or("installed")?)
    };
    let refused =
        |end: NotInstalled, expected| matches!(end, NotInstalled::Failed(it) if it == expected);
    assert!(refused(end(&runner(0o644)?, KEYS)?, Reason::NotRecognised));
    let small = KEYS.replace("100", "9");
    assert!(refused(end(&archive, &small)?, Reason::NotInstalled));
    assert!(refused(end(b"no archive", KEYS)?, Reason::NotInstalled));

    place.write_recipe(&archive, KEYS, &[ENGINE_TOML])?;
    fs::write(&download, vec![1; archive.len()])?;
    let damaged = place.install(&Interrupt::new())?.err().ok_or("installed")?;
    assert!(refused(damaged, Reason::Damaged));

    fs::remove_file(&download)?;
    let [found] = &place.found()?[..] else {
        return Err("expected one engine".into());
    };
    let lacking = found.lacks_download().ok_or("nothing is lacking")?;
    assert_eq!(lacking.file_name(), "runner.zip");
    assert!(matches!(
        place.install(&Interrupt::new())?,
        Err(NotInstalled::LacksDownload(0))
    ));
    assert!(place.loaded()?.is_empty());
    Ok(())
}

#[test]
fn an_engine_from_a_recipe_is_stopped_or_changed_without_a_trace() -> TestResult {
    let place = Place::new()?;
    let archive = runner(0o755)?;
    place.write_recipe(&archive, KEYS, &[ENGINE_TOML])?;
    let found = place.found()?.pop().ok_or("no engine")?;
    let at_the_end = Interrupt::new();
    let stopped =
        place
            .library
            .install_engine(&found, &place.shipped, &at_the_end, |copied, total| {
                if copied == total {
                    at_the_end.stop();
                }
            });
    assert!(matches!(
        stopped,
        Err(NotInstalled::Interrupted(Interruption::Stopped))
    ));

    // The same recipe, with other files of its own.
    let other = ("program/other", "", 0o644);
    place.write_recipe(&archive, KEYS, &[ENGINE_TOML, other])?;
    let changed =
        place
            .library
            .install_engine(&found, &place.shipped, &Interrupt::new(), |_, _| {});
    assert!(matches!(
        changed,
        Err(NotInstalled::Failed(Reason::Damaged))
    ));
    assert_eq!(fs::read_dir(place.path("library/incoming"))?.count(), 0);
    assert!(place.loaded()?.is_empty());
    Ok(())
}

#[test]
fn the_recipe_of_an_engine_never_joins_the_games() -> TestResult {
    let place = Place::new()?;
    let mut download = ZipWriter::new(File::create(place.path("drive/made.zip"))?);
    download.start_file("demo.gba", SimpleFileOptions::default())?;
    download.write_all(b"a game that comes with the engine")?;
    download.finish()?;
    let archive = fs::read(place.path("drive/made.zip"))?;
    fs::remove_file(place.path("drive/made.zip"))?;
    place.write_recipe(&archive, KEYS, &[ENGINE_TOML])?;
    for systems in [&[][..], &[SystemId::Gba, SystemId::Native]] {
        let contents = place.scan(&GameTypes::known(systems))?;
        assert_eq!(contents.engines.len(), 1);
        assert!(contents.games.is_empty() && contents.recipes.is_empty());
        assert!(contents.refused.is_empty(), "{:?}", contents.refused);
    }
    Ok(())
}
