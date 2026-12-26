//! A store in the library: installed from Hearth's own list, asked for games, then removed
//! ([ADR 0063](../../../../docs/adr/0063-stores-installed-apart.md)).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hearth_games::{GameId, Pace, ProfileId, SystemId};
use hearth_library::{
    FetchFailed, Fetcher, Game, HearthApps, InStore, Interrupt, Interruption, Library,
    NotInstalled, Place, StoreError, StorePlayer, StoreStart, Transfer,
};
use hearth_test_store::{CODE, Server, digest};
use serde_json::json;
use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::runner::Runner;

pub type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
pub type TestResult = Result<()>;

pub const STORE: &str = "hearth-test-store";
pub const RUN: &dyn Fn() -> Pace = &|| Pace::Run;

/// The headers of a 64 by 64 PNG image, all the library reads of a cover.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0\
\0\0\0\0IDAT\0\0\0\0";

/// The parts of a Windows program that tell it from another file.
pub fn program() -> Vec<u8> {
    let mut program = vec![0; 512];
    program[..2].copy_from_slice(b"MZ");
    program[0x3c] = 0x80;
    program[0x80..0x84].copy_from_slice(b"PE\0\0");
    program[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
    program[0x80 + 24 + 68] = 2;
    program
}

/// A console, the drive that has the store, and the server of that store.
pub struct Bench {
    dir: TempDir,
    pub server: Server,
    covers: &'static Covers,
}

impl Bench {
    pub fn new() -> Result<Self> {
        let bench = Self {
            dir: tempfile::tempdir()?,
            server: Server::start()?,
            covers: Box::leak(Box::new(Covers {
                is_connected: AtomicBool::new(true),
                asked: AtomicUsize::new(0),
            })),
        };
        bench.publish_store("drive", 1)?;
        Ok(bench)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Writes Hearth's list `number` in the directory `at`, signed with the one key of the
    /// test, with the revision of the store of that number beside it.
    fn publish_store(&self, at: &str, number: u64) -> TestResult {
        let at = self.path(at);
        fs::create_dir_all(&at)?;
        let content = b"store";
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        archive.start_file("recipe.toml", SimpleFileOptions::default())?;
        write!(
            archive,
            "format = 1\nid = \"{STORE}\"\nrevision = {number}\ntype = \"store\"\n\
             title = \"Test Store\"\nversion = \"1.0\"\nlicence = \"MIT\"\n\
             sources = \"https://example.org/store\"\nbuild = \"official\"\n\
             exec = [\"{{program}}/store\"]\n\n[[download]]\n\
             url = \"https://example.org/store\"\nsize = {}\nsha256 = \"{}\"\n\
             kind = \"file\"\nname = \"store\"\n",
            content.len(),
            digest(content),
        )?;
        let recipe = archive.finish()?.into_inner();
        fs::write(at.join("store"), content)?;
        fs::write(at.join("store.hearth-recipe"), &recipe)?;
        let list = at.join("index.toml");
        fs::write(
            &list,
            format!(
                "format = 1\nname = \"Hearth\"\nnumber = {number}\n\n[[recipe]]\n\
                 id = \"{STORE}\"\ntitle = \"Test Store\"\ntype = \"store\"\n\
                 revision = {number}\nfile = \"store.hearth-recipe\"\nsize = {}\n\
                 sha256 = \"{}\"\n",
                recipe.len(),
                digest(&recipe),
            ),
        )?;

        let keys = self.path("keys");
        let gpg = |arguments: &[&str], output: &Path| {
            let done = Command::new("gpg")
                .args(["--batch", "--quiet", "--yes", "--homedir"])
                .arg(&keys)
                .arg("--output")
                .arg(output)
                .args(arguments)
                .status()?;
            done.success().then_some(()).ok_or("gpg failed")?;
            Ok::<_, Box<dyn std::error::Error>>(())
        };
        if !keys.exists() {
            fs::DirBuilder::new().mode(0o700).create(&keys)?;
            let key = ["--quick-generate-key", "Test", "ed25519", "sign", "never"];
            gpg(
                &[&["--passphrase", ""][..], &key].concat(),
                &self.path("unused"),
            )?;
            gpg(&["--export"], &self.path("keyring.pgp"))?;
        }
        let list = list.to_str().ok_or("a path that is no text")?;
        gpg(&["--detach-sign", list], &at.join("index.toml.gpg"))
    }

    pub fn library(&self) -> Result<Library> {
        let apps = HearthApps::open(
            &self.path("drive"),
            &self.path("keyring.pgp"),
            &self.path("hearth-apps"),
        )?;
        Ok(
            Library::open(&self.path("data"), Path::new("catalog"), Path::new("disc"))?
                .with_hearth_apps(apps.ok_or("no list")?)
                .with_stores(Runner::new(&self.server, None))
                .with_fetcher(self.covers),
        )
    }

    /// Installs the store from the drive.
    pub fn install_store(&self, library: &Library) -> Result<Game> {
        let interrupt = Interrupt::new();
        let drive = [self.path("drive")];
        let scan = library.scan(&drive, &[SystemId::Native], &interrupt, |_| {})?;
        let recipes = scan.ok_or("interrupted")?.recipes;
        let found = recipes.first().ok_or("no recipe")?;
        let place = Place::Console;
        let installed = library.install_program(found, &BTreeMap::new(), place, &interrupt, |_| {});
        installed.map_err(|error| format!("{error:?}").into())
    }

    /// A library with the store, signed in.
    fn signed_in(&self) -> Result<Library> {
        let library = self.library()?;
        self.install_store(&library)?;
        library.sign_in_store(STORE, CODE, profile()?, "en", RUN)?;
        Ok(library)
    }
}

/// The one that signs in.
fn profile() -> Result<ProfileId> {
    Ok("936da01f9abd4d9d80c702af85c822a8".parse()?)
}

/// The server of the covers, which has one image and an old page, while there is a network.
struct Covers {
    is_connected: AtomicBool,
    asked: AtomicUsize,
}

impl Fetcher for &'static Covers {
    fn fetch(
        &self,
        url: &str,
        file: &Path,
        _: u64,
        _: &mut dyn FnMut(u64),
        _: &dyn Fn() -> bool,
    ) -> Result<(), FetchFailed> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if !self.is_connected.load(Ordering::Relaxed) {
            return Err(FetchFailed::Unreachable);
        }
        let content = match url {
            "https://example.org/quest.png" => PNG,
            "https://example.org/page.png" => b"<html>",
            _ => return Err(FetchFailed::NotGiven),
        };
        fs::write(file, content).map_err(|_| FetchFailed::Failed)
    }
}

/// Asks the library for a game of the store, on the console.
pub fn ask(library: &Library, game: &str) -> Result<Transfer> {
    let game = InStore {
        store: STORE.into(),
        game: game.into(),
    };
    let cover = Some("https://example.org/quest.png");
    let asked = library.ask_store_for(&game, "The Quest", cover, "en", Place::Console)?;
    Ok(asked.ok_or("no room")?)
}

/// Brings a game that the console lacks.
pub fn bring(library: &Library, transfer: &Transfer) -> Result<Game, NotInstalled> {
    let game = library.install_from_store(transfer, &Interrupt::new(), |_| {})?;
    game.ok_or(NotInstalled::Library(hearth_library::Error::DriveAway))
}

fn is_whole(game: &Game) -> bool {
    let files = game.files.as_ref();
    files.is_some_and(|files| files.content.is_file())
}

#[test]
fn a_store_is_no_game_and_goes_with_what_it_keeps() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    assert_eq!(library.games()?, []);
    let [store] = library.stores()?.try_into().map_err(|_| "one store")?;
    let state = bench.path("data/stores").join(store.id.to_string());
    assert!(state.join("state/session.json").is_file());

    // Its session outlives a newer version, and a start.
    bench.publish_store("drive", 2)?;
    drop(library);
    let library = bench.library()?;
    bench.install_store(&library)?;
    let (_, revision) = library.installed_program(STORE)?.ok_or("no store")?;
    assert_eq!(revision, 2);
    assert_eq!(library.list_store(STORE, "en", RUN)?, []);

    assert!(library.remove_store(STORE, "en", RUN)?);
    assert!(!bench.server.has_session());
    assert!(!state.exists());
    assert_eq!(library.stores()?, []);
    assert!(!library.remove_store(STORE, "en", RUN)?);
    let gone = library.list_store(STORE, "en", RUN);
    assert_eq!(gone, Err(StoreError::Missing));

    // A power cut during the removal.
    fs::create_dir_all(state.join("state"))?;
    drop(library);
    drop(bench.library()?);
    assert!(!state.exists());
    Ok(())
}

#[test]
fn the_games_of_the_account_show_without_the_network() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let covers = bench.covers;
    covers.is_connected.store(false, Ordering::Relaxed);
    assert_eq!(library.known_store_games(STORE), None);
    bench.server.publish("quest", "The Quest", &[], json!({}));
    let listed = library.list_store(STORE, "en", RUN)?;
    let known = library.known_store_games(STORE);
    assert_eq!(known.as_deref(), Some(&listed[..]));
    let signed_in = library.store_account(STORE).ok_or("no account")?;
    assert_eq!(signed_in.profile, profile()?);

    let cover = listed[0].cover.as_deref().ok_or("no cover")?;
    let of = |address| library.store_cover(STORE, address, &|| false);
    assert_eq!(of(cover), Err(FetchFailed::Unreachable));
    covers.is_connected.store(true, Ordering::Relaxed);
    assert_eq!(of(cover)?.as_deref(), Some(PNG));
    let absent = [
        "https://example.org/page.png",
        "https://example.org/none.png",
    ];
    for address in absent {
        assert_eq!(of(address)?, None);
    }
    covers.asked.store(0, Ordering::Relaxed);
    assert_eq!(of(cover)?.as_deref(), Some(PNG));
    assert_eq!(of(absent[0])?, None);
    assert_eq!(covers.asked.load(Ordering::Relaxed), 0);

    // Only the covers of the games of the last list are kept.
    library.list_store(STORE, "en", RUN)?;
    let store = library.stores()?.pop().ok_or("no store")?;
    let kept = bench.path("data/stores").join(store.id.to_string());
    assert_eq!(fs::read_dir(kept.join("covers"))?.count(), 1);

    library.sign_out_store(STORE, "en", RUN)?;
    assert_eq!(library.known_store_games(STORE), None);
    assert_eq!(library.store_account(STORE), None);
    assert!(!kept.join("covers").exists());
    Ok(())
}

#[test]
fn a_store_has_a_say_in_the_start_of_its_game_only_with_a_network() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let answer = json!({
        "program": "bin/quest.exe",
        "arguments": ["-full"],
        "working_directory": "bin",
        "offline_arguments": ["-player={player}"],
        "token": { "item": 7 },
    });
    let files = [("bin/quest.exe", &program[..])];
    bench.server.publish("quest", "The Quest", &files, answer);
    let transfer = ask(&library, "quest")?;
    let game = bring(&library, &transfer).map_err(|error| format!("{error:?}"))?;

    let player = StorePlayer {
        profile: profile()?,
        name: "Ana",
        language: "en",
    };
    let start = |has_network, pace: &dyn Fn() -> Pace| {
        let start = library.store_start(&game, player, r"Z:\proof", has_network, pace);
        start.ok_or("not of a store")
    };
    let offline = StoreStart {
        arguments: vec!["-full".into(), "-player=Ana".into()],
        working_directory: Some("bin".into()),
        proof: None,
    };
    assert_eq!(start(false, RUN)?, offline);
    assert_eq!(start(true, &|| Pace::Stop)?, offline);

    // The account is that of one profile.
    let other = StorePlayer {
        profile: ProfileId::generate(),
        ..player
    };
    let start_of_other = library.store_start(&game, other, "", true, RUN);
    assert_eq!(start_of_other.as_ref(), Some(&offline));

    let online = start(true, RUN)?;
    assert_eq!(
        online.arguments,
        ["-full", "-token=access-1", r"-proof=Z:\proof"]
    );
    assert_eq!(fs::read_to_string(online.proof.ok_or("no proof")?)?, "7");

    assert!(library.remove_store(STORE, "en", RUN)?);
    assert_eq!(start(true, RUN)?, offline);

    let elsewhere = Game {
        store: None,
        ..game.clone()
    };
    let start = library.store_start(&elsewhere, player, "", true, RUN);
    assert_eq!(start, None);
    Ok(())
}

#[test]
fn a_game_of_a_store_is_a_game_and_outlives_it() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let files = [("bin/quest.exe", &program[..]), ("data", b"level")];
    let answer = json!({
        "program": "bin/quest.exe",
        "arguments": ["-full"],
        "offline_arguments": ["-player={player}"],
    });
    bench.server.publish("quest", "The Quest", &files, answer);
    let transfer = ask(&library, "quest")?;
    let told = Cell::new(None);
    let game = library.install_from_store(&transfer, &Interrupt::new(), |progress| {
        told.set(Some(progress));
    });
    let game = game.map_err(|error| format!("{error:?}"))?;
    let game = game.ok_or("a game that replaces nothing")?;
    let told = told.get().ok_or("nothing told")?;
    let size = program.len() as u64 + 5;
    assert_eq!((told.size, told.progress.received), (size, size));
    assert_eq!(told.progress.to_write, 0);

    assert_eq!(game.id, GameId::of_store(STORE, "quest"));
    assert_eq!(
        (game.system, game.title.as_str(), game.size),
        (SystemId::Pc, "The Quest", size)
    );
    assert_eq!(
        fs::read(game.cover.as_ref().ok_or("no cover")?)?,
        PNG.to_vec()
    );
    assert!(is_whole(&game));
    let install = library.store_install(&game).ok_or("no record")?;
    assert_eq!(install.program.ok_or("no program")?.arguments, ["-full"]);
    let [listed] = library
        .list_store(STORE, "en", RUN)?
        .try_into()
        .map_err(|_| "one game")?;
    assert_eq!(listed.version, Some(install.version));

    // A run that was cut before it could tell ends with the game.
    let again = bring(&library, &transfer).map_err(|error| format!("{error:?}"))?;
    assert_eq!(again, game);
    library.remove_transfer(transfer.id)?;

    assert!(library.remove_store(STORE, "en", RUN)?);
    assert_eq!(library.games()?, std::slice::from_ref(&game));
    assert!(library.store_install(&game).is_some());

    // Without the database, the game is known by its own file.
    drop(library);
    fs::remove_file(bench.path("data/library/library.sqlite"))?;
    let library = bench.library()?;
    let [found] = library.games()?.try_into().map_err(|_| "one game")?;
    let added = found.added;
    assert_eq!(found, Game { added, ..game });
    assert!(library.remove(&found.id, |_| {})?);
    assert_eq!(library.games()?, []);
    Ok(())
}

#[test]
fn a_cover_comes_with_its_game_at_the_latest() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let files = [("quest.exe", &program[..])];
    let answer = json!({ "program": "quest.exe" });
    bench.server.publish("quest", "The Quest", &files, answer);
    let covers = bench.covers;
    // The cover of the transfer when it was asked for, and that of the game.
    let install = |is_connected: bool| -> Result<_> {
        covers.asked.store(0, Ordering::Relaxed);
        let transfer = ask(&library, "quest")?;
        assert_eq!(covers.asked.load(Ordering::Relaxed), 0, "nothing waits");
        covers.is_connected.store(is_connected, Ordering::Relaxed);
        let game = bring(&library, &transfer).map_err(|error| format!("{error:?}"))?;
        let shown = library.transfer_cover(transfer.id)?;
        library.remove_transfer(transfer.id)?;
        let cover = game.cover.as_ref().map(fs::read).transpose()?;
        assert!(library.remove(&game.id, |_| {})?);
        Ok((shown, cover))
    };
    let cover = Some(PNG.to_vec());
    assert_eq!(install(false)?, (None, None), "the game comes all the same");
    assert_eq!(install(true)?, (None, cover.clone()));
    assert_eq!(install(false)?, (cover.clone(), cover), "it is kept");
    Ok(())
}

#[test]
fn a_newer_version_takes_the_place_of_the_older_one_at_once() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let data = vec![b'x'; 3_000_000];
    let answer = json!({ "program": "quest.exe" });
    let publish = |files: &[(&str, &[u8])]| {
        let server = &bench.server;
        server.publish("quest", "The Quest", files, answer.clone());
    };
    publish(&[
        ("quest.exe", &program),
        ("same", b"level"),
        ("changed", b"one"),
        ("old/gone", b"one"),
    ]);
    let game = bring(&library, &ask(&library, "quest")?).map_err(|error| format!("{error:?}"))?;
    let content = |library: &Library| -> Result<PathBuf> {
        let files = library.game(&game.id)?.and_then(|game| game.files);
        Ok(files
            .and_then(|files| files.content_dir)
            .ok_or("no files")?)
    };
    let place = content(&library)?;
    let same = fs::metadata(place.join("same"))?.ino();
    let older = library.store_install(&game).ok_or("no record")?;

    publish(&[
        ("quest.exe", &program),
        ("same", b"level"),
        ("changed", b"two"),
        ("new", &data),
    ]);
    let update = library.ask_store_to_update(&game.id)?.ok_or("no room")?;
    bench.server.sent();
    bench.server.cut_after(1_000_000);
    let install = |library: &Library| {
        let brought = library.install_from_store(&update, &Interrupt::new(), |_| {});
        brought.map_err(|error| format!("{error:?}"))
    };
    assert!(install(&library).is_err());
    bench.server.repair();
    assert_eq!(install(&library)?, None, "the older version is still there");
    assert!(bench.server.sent() < 3_500_000, "it goes on");
    assert_eq!(fs::read(place.join("changed"))?, b"one");
    assert_eq!(fs::read(place.join("old/gone"))?, b"one");
    assert!(!place.join("new").exists());

    // All of it is there: neither a start nor the network is waited for.
    drop(library);
    let library = bench.library()?;
    bench.server.sent();
    assert_eq!(install(&library)?, None);
    assert_eq!(bench.server.sent(), 0);
    let updated = library
        .replace_from_store(&update)
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!((updated.id, updated.added), (game.id, game.added));
    assert_eq!(updated.size, (program.len() + 8 + data.len()) as u64);
    let cover = updated.cover.as_ref().ok_or("no cover")?;
    assert_eq!(fs::read(cover)?, PNG.to_vec());
    let place = content(&library)?;
    assert_eq!(fs::read(place.join("changed"))?, b"two");
    assert_eq!(fs::read(place.join("new"))?, data);
    assert_eq!(fs::metadata(place.join("same"))?.ino(), same);
    assert!(!place.join("old/gone").exists());
    let newer = library.store_install(&updated).ok_or("no record")?;
    assert_ne!(newer.version, older.version);

    // A run that was cut before it could tell ends with the newer version, whatever is left of
    // the older one.
    bench.server.sent();
    assert_eq!(install(&library)?.as_ref(), Some(&updated));
    assert_eq!(bench.server.sent(), 0);
    assert_eq!(library.replace_from_store(&update).ok(), Some(updated));
    assert!(library.remove_transfer(update.id)?);

    // A game removed meanwhile does not come back.
    let update = library.ask_store_to_update(&game.id)?.ok_or("no room")?;
    let brought = library.install_from_store(&update, &Interrupt::new(), |_| {});
    assert!(matches!(brought, Ok(None)));
    assert!(library.remove(&game.id, |_| {})?);
    assert!(library.replace_from_store(&update).is_err());
    assert_eq!(library.games()?, []);
    Ok(())
}

#[test]
fn a_game_whose_program_the_store_does_not_say_is_looked_at() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let files = [("Tool.exe", &program[..]), ("TheQuest.exe", &program[..])];
    bench
        .server
        .publish("quest", "The Quest", &files, json!({}));
    let game = bring(&library, &ask(&library, "quest")?).map_err(|error| format!("{error:?}"))?;
    let files = game.files.ok_or("no files")?;
    assert!(files.content.ends_with("content/TheQuest.exe"));

    bench
        .server
        .publish("text", "Text", &[("read.me", b"nothing")], json!({}));
    assert!(matches!(
        bring(&library, &ask(&library, "text")?),
        Err(NotInstalled::Failed(_))
    ));
    Ok(())
}

#[test]
fn a_transfer_goes_on_where_it_was() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let data: Vec<u8> = (0..3_000_000u32).map(|n| n.to_le_bytes()[1]).collect();
    let program = program();
    let files = [("data", &data[..]), ("quest.exe", &program[..])];
    let publish = |files: &[(&str, &[u8])]| {
        let answer = json!({ "program": "quest.exe" });
        bench.server.publish("quest", "The Quest", files, answer);
    };
    publish(&files);
    let transfer = ask(&library, "quest")?;

    let interrupt = Interrupt::new();
    interrupt.stop();
    let stopped = library.install_from_store(&transfer, &interrupt, |_| {});
    assert!(matches!(
        stopped,
        Err(NotInstalled::Interrupted(Interruption::Stopped))
    ));

    bench.server.cut_after(1_000_000);
    let cut = bring(&library, &transfer);
    assert!(matches!(cut, Err(NotInstalled::Store(StoreError::Network))));
    bench.server.repair();
    bench.server.sent();
    let size = 3_000_000 + program.len() as u64;
    library.record_size(transfer.id, size)?;
    let transfer = library.transfer(transfer.id)?.ok_or("no transfer")?;
    let first = Cell::new(None);
    let game = library.install_from_store(&transfer, &Interrupt::new(), |progress| {
        first.set(first.get().or(Some(progress)));
    });
    assert!(
        game.map_err(|error| format!("{error:?}"))?
            .is_some_and(|game| is_whole(&game))
    );
    assert_eq!(bench.server.sent(), size - 1_000_000);
    let first = first.get().ok_or("nothing told")?;
    assert_eq!((first.size, first.progress.received), (size, 1_000_000));
    Ok(())
}

#[test]
fn a_game_that_does_not_fit_beside_the_other_transfers_is_not_brought() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let files = [("quest.exe", &program[..])];
    bench
        .server
        .publish("quest", "The Quest", &files, json!({}));
    let free = library.free_space(Place::Console)?.ok_or("no console")?;
    let other = ask(&library, "other")?;
    let mut progress = other.progress;
    progress.to_write = free;
    library.record_progress(other.id, progress)?;
    let transfer = ask(&library, "quest");
    assert!(transfer.is_err(), "the list has no room for it");

    progress.to_write = 0;
    library.record_progress(other.id, progress)?;
    let transfer = ask(&library, "quest")?;
    progress.to_write = free;
    library.record_progress(other.id, progress)?;
    assert!(matches!(
        bring(&library, &transfer),
        Err(NotInstalled::Store(StoreError::NoRoom))
    ));
    Ok(())
}

#[test]
fn a_power_cut_while_a_version_takes_its_place_loses_neither_game_nor_version() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let publish = |name: &str, level: &[u8]| {
        let files = [(name, &program[..]), ("level", level)];
        let answer = json!({ "program": name });
        bench.server.publish("quest", "The Quest", &files, answer);
    };
    publish("quest.exe", b"one");
    let game = bring(&library, &ask(&library, "quest")?).map_err(|error| format!("{error:?}"))?;
    publish("newer.exe", b"two");
    let update = library.ask_store_to_update(&game.id)?.ok_or("no room")?;
    let brought = library.install_from_store(&update, &Interrupt::new(), |_| {});
    assert!(matches!(brought, Ok(None)));

    // As the power goes just after the two changed places: the library still describes the
    // older one, whose deletion has begun.
    let whole = bench.path("data/library/transfers");
    let whole = whole.join(update.id.to_string()).join("whole");
    let older = bench.path("older");
    let place = bench.path("data/library/games").join(game.id.to_string());
    let copied = Command::new("cp")
        .arg("-a")
        .args([&place, &older])
        .status()?;
    assert!(copied.success());
    let database = bench.path("data/library/library.sqlite");
    let before = bench.path("before.sqlite");
    drop(library);
    fs::copy(&database, &before)?;
    let library = bench.library()?;
    library
        .replace_from_store(&update)
        .map_err(|error| format!("{error:?}"))?;
    drop(library);
    fs::copy(&before, &database)?;
    fs::rename(older, &whole)?;
    fs::remove_file(whole.join("content/level"))?;

    let library = bench.library()?;
    let found = library.game(&game.id)?.ok_or("no game")?;
    assert!(is_whole(&found));
    assert_eq!(found.added, game.added);
    assert_ne!(found.store, game.store);
    let ended = library.install_from_store(&update, &Interrupt::new(), |_| {});
    assert_eq!(ended.map_err(|error| format!("{error:?}"))?, Some(found));
    assert_eq!(fs::read(place.join("content/level"))?, b"two");
    Ok(())
}

#[test]
fn a_store_writes_nowhere_but_in_the_directory_of_its_request() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.signed_in()?;
    let program = program();
    let publish = |level: &[u8]| {
        let files = [("quest.exe", &program[..]), ("level", level)];
        let answer = json!({ "program": "quest.exe" });
        bench.server.publish("quest", "The Quest", &files, answer);
    };
    publish(b"one");
    let game = bring(&library, &ask(&library, "quest")?).map_err(|error| format!("{error:?}"))?;
    publish(b"two");
    let update = library.ask_store_to_update(&game.id)?.ok_or("no room")?;
    let install = || library.install_from_store(&update, &Interrupt::new(), |_| {});
    bench.server.cut_after(0);
    assert!(install().is_err());
    bench.server.repair();

    // What a hostile program can leave for the next run.
    let secret = bench.path("secret");
    fs::write(&secret, "secret")?;
    let directory = bench.path("data/library/transfers");
    let directory = directory.join(update.id.to_string());
    let request = directory.join("request");
    fs::remove_file(request.join("record"))?;
    for name in ["whole", "updated"] {
        symlink(&secret, request.join(name))?;
    }
    install().map_err(|error| format!("{error:?}"))?;
    assert_eq!(fs::read(&secret)?, b"secret");
    assert_eq!(fs::read(directory.join("whole/content/level"))?, b"two");
    Ok(())
}

#[test]
fn an_account_never_passes_from_a_player_to_another() -> TestResult {
    let bench = Bench::new()?;
    let library = bench.library()?;
    bench.install_store(&library)?;
    let ada = library.create_profile("cubes/fox")?.id;
    let bob = library.create_profile("cubes/owl")?.id;
    let sign_in = |code: &str, player| library.sign_in_store(STORE, code, player, "en", RUN);
    let holder = || {
        library
            .store_account(STORE)
            .map(|signed_in| signed_in.profile)
    };
    sign_in(CODE, ada)?;

    // The store refuses: nothing changed.
    assert_eq!(sign_in("wrong", bob).err(), Some(StoreError::Refused));
    assert_eq!(holder(), Some(ada));
    // It was stopped, perhaps once it had the session of the other.
    let stopped = library.sign_in_store(STORE, CODE, bob, "en", &|| Pace::Stop);
    assert_eq!(stopped.err(), Some(StoreError::Stopped));
    assert_eq!(holder(), None);
    // What it left stays nobody's, whatever the store says next.
    assert_eq!(sign_in("wrong", bob).err(), Some(StoreError::Refused));
    assert_eq!(holder(), None);
    let store = library.stores()?.pop().ok_or("no store")?;
    let state = bench
        .path("data/stores")
        .join(store.id.to_string())
        .join("state");
    fs::write(state.join("left"), "")?;
    drop(library);
    let library = bench.library()?;
    assert_eq!(fs::read_dir(&state)?.count(), 0);

    let sign_in = |code: &str, player| library.sign_in_store(STORE, code, player, "en", RUN);
    let holder = || library.store_account(STORE);
    sign_in(CODE, ada)?;
    library.list_store(STORE, "en", RUN)?;
    assert!(library.remove_profile(&ada)?);
    assert_eq!(holder(), None);
    assert_eq!(library.known_store_games(STORE), None);
    assert_eq!(fs::read_dir(&state)?.count(), 0);
    Ok(())
}
