//! The saves of a game, on the console and at its store
//! ([ADR 0063](../../../../docs/adr/0063-stores-installed-apart.md#saves)).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use hearth_games::{Pace, ProfileId};
use hearth_library::{ChosenSave, DifferentSaves, Game, Library, StoreError, StoreSaves};
use hearth_test_store::CODE;
use rustix::fs::{CWD, FileType, Mode, mknodat};
use serde_json::json;

use crate::library::{Bench, RUN, Result, STORE, TestResult, ask, bring, program};

/// Where the game saves, as it spells it.
const PLACE: &str = "environment/drive_c/users/steamuser/Documents/QUEST";

/// A console with a game whose saves its store keeps, and the player who signed in there.
struct Console {
    bench: Bench,
    library: Library,
    game: Game,
    player: ProfileId,
}

impl Console {
    fn new() -> Result<Self> {
        let bench = Bench::new()?;
        let library = bench.library()?;
        bench.install_store(&library)?;
        let player = library.create_profile("cubes/fox")?.id;
        library.sign_in_store(STORE, CODE, player, "en", RUN)?;
        let answer = json!({
            "program": "bin/quest.exe",
            "saves": { "saves": { "in": "user", "path": "Documents/Quest" } },
        });
        let program = program();
        let files = [("bin/quest.exe", &program[..])];
        bench.server.publish("quest", "The Quest", &files, answer);
        let transfer = ask(&library, "quest")?;
        let game = bring(&library, &transfer).map_err(|error| format!("{error:?}"))?;
        Ok(Self {
            bench,
            library,
            game,
            player,
        })
    }

    fn save_dir(&self, player: &ProfileId) -> Result<PathBuf> {
        let created = self.library.create_save_dir(player, &self.game.id)?;
        Ok(created.ok_or("no profile")?)
    }

    fn place(&self) -> Result<PathBuf> {
        Ok(self.save_dir(&self.player)?.join(PLACE))
    }

    fn prepare(&self, chosen: Option<&ChosenSave>) -> Result<StoreSaves> {
        let (library, game) = (&self.library, &self.game);
        Ok(library.prepare_store_save(game, &self.player, chosen, "en", RUN)?)
    }

    /// The two saves between which the player has to choose.
    fn differ(&self) -> Result<DifferentSaves> {
        match self.prepare(None)? {
            StoreSaves::Differ(saves) => Ok(saves),
            StoreSaves::Ready => Err("nothing to choose".into()),
        }
    }

    /// The game saves `level`, then ends.
    fn play(&self, level: &str) -> TestResult {
        self.mark(false)?;
        let place = self.place()?;
        fs::create_dir_all(&place)?;
        fs::write(place.join("slot1"), level)?;
        self.mark(true)
    }

    fn mark(&self, ended: bool) -> TestResult {
        Ok(self
            .library
            .mark_store_save(&self.game.id, &self.player, ended)?)
    }

    fn send(&self) -> TestResult {
        Ok(self.library.send_store_saves("en", RUN)?)
    }

    fn level(&self) -> Result<String> {
        Ok(fs::read_to_string(self.place()?.join("slot1"))?)
    }

    fn level_at_store(&self) -> Option<String> {
        self.bench.server.save("quest")?.remove("slot1")
    }

    /// The earlier saves, the oldest first.
    fn history(&self) -> Result<Vec<String>> {
        let history = self.bench.path("data/history");
        let history = history
            .join(self.player.to_string())
            .join(self.game.id.to_string());
        let mut levels = BTreeMap::new();
        for entry in fs::read_dir(history).into_iter().flatten() {
            let entry = entry?;
            let number: u64 = entry.file_name().to_string_lossy().parse()?;
            let slot = entry.path().join("save").join(PLACE).join("slot1");
            levels.insert(number, fs::read_to_string(slot)?);
        }
        Ok(levels.into_values().collect())
    }
}

#[test]
fn the_side_that_moved_forward_gives_its_save_to_the_other() -> TestResult {
    let console = Console::new()?;
    assert_eq!(console.prepare(None)?, StoreSaves::Ready);
    console.play("1")?;
    console.send()?;
    assert_eq!(console.level_at_store().as_deref(), Some("1"));

    // Another machine played on. The folder keeps the name that the game gave it.
    console.bench.server.hold_save("quest", &[("slot1", "2")]);
    assert_eq!(console.prepare(None)?, StoreSaves::Ready);
    assert_eq!(console.level()?, "2");
    assert_eq!(console.history()?, ["1"]);
    let parent = console.place()?.join("..");
    assert_eq!(fs::read_dir(parent)?.count(), 1);

    // Offline, then connected again.
    console.play("3")?;
    assert_eq!(console.prepare(None)?, StoreSaves::Ready);
    assert_eq!(console.level()?, "3");
    console.send()?;
    assert_eq!(console.level_at_store().as_deref(), Some("3"));
    Ok(())
}

#[test]
fn only_what_a_game_left_as_it_ended_is_sent() -> TestResult {
    let console = Console::new()?;
    console.play("1")?;
    console.mark(false)?;
    console.send()?;
    assert_eq!(console.level_at_store(), None, "it crashed");

    console.mark(true)?;
    console.send()?;
    assert_eq!(console.level_at_store().as_deref(), Some("1"));

    // What the store received meanwhile is not lost.
    console.play("2")?;
    console.bench.server.hold_save("quest", &[("slot1", "3")]);
    console.send()?;
    assert_eq!(console.level_at_store().as_deref(), Some("3"));
    Ok(())
}

#[test]
fn the_player_chooses_when_both_moved_forward_and_loses_neither() -> TestResult {
    let console = Console::new()?;
    let server = &console.bench.server;
    console.play("1")?;
    server.hold_save("quest", &[("slot1", "2")]);
    let differ = console.differ()?;
    assert!(differ.store.written.is_some());
    assert_eq!(console.level()?, "1");

    // The store holds another one since the question.
    server.hold_save("quest", &[("slot1", "3")]);
    let chosen = ChosenSave::Store(differ);
    assert!(matches!(
        console.prepare(Some(&chosen))?,
        StoreSaves::Differ(_)
    ));

    let chosen = ChosenSave::Store(console.differ()?);
    assert_eq!(console.prepare(Some(&chosen))?, StoreSaves::Ready);
    assert_eq!(console.level()?, "3");
    assert_eq!(console.history()?, ["1"]);

    console.play("4")?;
    server.hold_save("quest", &[("slot1", "5")]);
    let chosen = ChosenSave::Console(console.differ()?);
    assert_eq!(console.prepare(Some(&chosen))?, StoreSaves::Ready);
    assert_eq!(console.level()?, "4");
    assert_eq!(console.level_at_store().as_deref(), Some("4"));
    assert_eq!(console.history()?, ["1", "5"]);

    // The same save on both sides asks nothing.
    console.play("6")?;
    server.hold_save("quest", &[("slot1", "6")]);
    assert_eq!(console.prepare(None)?, StoreSaves::Ready);
    Ok(())
}

#[test]
fn the_account_serves_the_player_who_signed_in() -> TestResult {
    let console = Console::new()?;
    console
        .bench
        .server
        .hold_save("quest", &[("slot1", "of the account")]);
    let other = console.library.create_profile("cubes/owl")?.id;
    let (library, game) = (&console.library, &console.game);
    let ready = library.prepare_store_save(game, &other, None, "en", RUN)?;
    assert_eq!(ready, StoreSaves::Ready);
    assert_eq!(fs::read_dir(console.save_dir(&other)?)?.count(), 0);
    library.mark_store_save(&game.id, &other, true)?;
    assert_eq!(fs::read_dir(console.save_dir(&other)?)?.count(), 0);
    Ok(())
}

#[test]
fn a_save_takes_the_place_of_what_an_overlay_hid() -> TestResult {
    let console = Console::new()?;
    let hidden = console
        .save_dir(&console.player)?
        .join("environment/drive_c/users/steamuser/Documents");
    fs::create_dir_all(hidden.parent().ok_or("no parent")?)?;
    mknodat(CWD, &hidden, FileType::CharacterDevice, Mode::empty(), 0)?;
    console.bench.server.hold_save("quest", &[("slot1", "1")]);
    assert_eq!(console.prepare(None)?, StoreSaves::Ready);
    assert_eq!(fs::read_to_string(hidden.join("Quest/slot1"))?, "1");
    Ok(())
}

#[test]
fn a_save_that_a_link_leads_to_is_not_sent() -> TestResult {
    let console = Console::new()?;
    let secret = console.bench.path("secret");
    fs::create_dir(&secret)?;
    fs::write(secret.join("slot1"), "secret")?;
    let place = console.place()?;
    fs::create_dir_all(place.parent().ok_or("no parent")?)?;
    symlink(&secret, &place)?;
    console.mark(true)?;
    console.send()?;
    assert_eq!(console.level_at_store(), None);

    // Nor is it taken for a missing one.
    console.bench.server.hold_save("quest", &[("slot1", "1")]);
    assert!(console.prepare(None).is_err());
    assert_eq!(fs::read_link(&place)?, secret);
    Ok(())
}

#[test]
fn a_save_agreed_on_with_an_account_is_not_the_one_of_another() -> TestResult {
    let console = Console::new()?;
    console.play("1")?;
    console.send()?;
    let record = console.save_dir(&console.player)?.join(".store.json");
    let mut agreed: serde_json::Value = serde_json::from_slice(&fs::read(&record)?)?;
    agreed["agreed"]["account"] = "of another".into();
    fs::write(&record, agreed.to_string())?;
    console.bench.server.hold_save("quest", &[("slot1", "2")]);
    console.differ()?;
    assert_eq!(console.level()?, "1");
    Ok(())
}

#[test]
fn an_empty_save_of_the_store_replaces_nothing() -> TestResult {
    let console = Console::new()?;
    console.play("1")?;
    console.send()?;
    console.bench.server.hold_save("quest", &[]);
    assert!(console.prepare(None).is_err());
    assert_eq!(console.level()?, "1");
    assert_eq!(console.history()?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_game_that_starts_again_keeps_its_save_from_being_sent_until_it_ends() -> TestResult {
    let console = Console::new()?;
    console.play("1")?;
    // It starts while the save is on its way: what it ends with is still to send.
    let looks = Cell::new(0);
    let pace = || {
        looks.set(looks.get() + 1);
        if looks.get() == 1 {
            assert!(console.play("2").is_ok());
        }
        Pace::Run
    };
    console.library.send_store_saves("en", &pace)?;
    assert_eq!(console.level_at_store().as_deref(), Some("1"));
    console.send()?;
    assert_eq!(console.level_at_store().as_deref(), Some("2"));
    Ok(())
}

#[test]
fn the_save_of_the_console_that_was_chosen_is_played_even_if_it_cannot_be_sent() -> TestResult {
    let console = Console::new()?;
    console.play("1")?;
    // The program of this store sends text alone.
    let not_sent = console.place()?.join("slot2");
    fs::write(&not_sent, [0xff])?;
    console.bench.server.hold_save("quest", &[("slot1", "2")]);
    let chosen = ChosenSave::Console(console.differ()?);
    assert_eq!(console.prepare(Some(&chosen))?, StoreSaves::Ready);
    assert_eq!(console.level_at_store().as_deref(), Some("2"));
    assert_eq!(console.history()?, ["2"]);

    assert_eq!(console.prepare(None)?, StoreSaves::Ready, "it asks once");
    assert_eq!(console.level()?, "1");
    fs::remove_file(not_sent)?;
    console.play("3")?;
    console.send()?;
    assert_eq!(console.level_at_store().as_deref(), Some("3"));
    Ok(())
}

#[test]
fn nobody_signs_in_while_a_save_is_between_the_console_and_the_store() -> TestResult {
    let console = Console::new()?;
    console.play("1")?;
    let library = &console.library;
    let other = library.create_profile("cubes/owl")?.id;
    let refusals = Cell::new(0);
    let pace = || {
        let signed_in = library.sign_in_store(STORE, CODE, other, "en", &|| Pace::Stop);
        refusals.set(refusals.get() + u32::from(signed_in.err() == Some(StoreError::Stopped)));
        Pace::Run
    };
    library.send_store_saves("en", &pace)?;
    assert!(refusals.get() > 0);
    assert_eq!(console.level_at_store().as_deref(), Some("1"));
    let account = library.store_account(STORE).ok_or("no account")?;
    assert_eq!(account.profile, console.player);
    Ok(())
}
