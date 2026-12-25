//! The computers of the player and the games they offer, against real files.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use hearth_games::{GameId, SystemId};
use hearth_library::{
    ComputerEntry, ComputerGame, ComputerId, DISC_READER, Error, Library, PairedComputer, Place,
};
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The headers of a 64 by 64 PNG image, all the library reads of a cover.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0\
                     \0\0\0\0IDAT\0\0\0\0";

const ADDRESS: &str = "192.0.2.7:47984";

struct Console {
    dir: TempDir,
    library: Library,
}

fn open(root: &Path) -> Result<Library, Error> {
    Library::open(&root.join("data"), root, Path::new(DISC_READER))
}

fn game(number: u32, title: &str) -> ComputerGame {
    ComputerGame {
        number,
        title: title.to_owned(),
        cover: None,
    }
}

impl Console {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let library = open(dir.path())?;
        Ok(Self { dir, library })
    }

    /// The same storage after a restart of the console.
    fn restarted(self) -> Result<Self, Error> {
        let Self { dir, library } = self;
        drop(library);
        let library = open(dir.path())?;
        Ok(Self { dir, library })
    }

    fn data(&self, relative: &str) -> PathBuf {
        self.dir.path().join("data").join(relative)
    }

    fn pair(
        &self,
        name: &str,
        certificate: &str,
        again: Option<ComputerId>,
    ) -> Result<PairedComputer, Box<dyn std::error::Error>> {
        let new = self.library.new_computer()?;
        let record = format!(
            "name = \"{name}\"\naddress = {ADDRESS:?}\nhardware_address = [2, 0, 0, 0, 0, 1]\n"
        );
        fs::write(new.directory().join("computer.toml"), record)?;
        fs::write(new.directory().join("computer.pem"), certificate)?;
        fs::write(new.directory().join("console.key"), "key")?;
        Ok(self.library.keep_computer(new, again)?)
    }

    fn add(&self, computer: &ComputerId, games: &[ComputerGame]) -> Result<Vec<GameId>, Error> {
        let mut added = Vec::new();
        self.library
            .add_computer_games(computer, games, |game| added.push(game.id))?;
        Ok(added)
    }

    fn entry(&self, id: &GameId) -> Result<ComputerEntry, Box<dyn std::error::Error>> {
        Ok(self.library.computer_game(id)?.ok_or("no such entry")?)
    }

    fn numbers(&self, computer: &ComputerId) -> Result<Vec<u32>, Error> {
        let entries = self.library.computer_games(computer)?;
        let mut numbers: Vec<_> = entries.iter().map(|entry| entry.number).collect();
        numbers.sort_unstable();
        Ok(numbers)
    }
}

#[test]
fn a_paired_computer_is_kept_for_its_owner_alone() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desk\u{202e}top", "A", None)?;
    assert_eq!(computer.name, "Desktop");
    assert_eq!(computer.address, ADDRESS.parse()?);
    assert!(computer.can_be_woken);

    let console = console.restarted()?;
    assert_eq!(
        console.library.computers()?,
        std::slice::from_ref(&computer)
    );
    for private in [
        console.data("computers"),
        console.library.computer_dir(&computer.id),
    ] {
        assert_eq!(fs::metadata(private)?.permissions().mode() & 0o777, 0o700);
    }
    Ok(())
}

#[test]
fn a_pairing_that_does_not_end_leaves_nothing() -> TestResult {
    let console = Console::new()?;
    let new = console.library.new_computer()?;
    fs::write(new.directory().join("console.key"), "key")?;
    drop(new);
    assert_eq!(fs::read_dir(console.data("computers/incoming"))?.count(), 0);

    let new = console.library.new_computer()?;
    let without_record = console.library.keep_computer(new, None);
    assert!(matches!(without_record, Err(Error::Io(_))));
    assert_eq!(console.library.computers()?, []);

    // A power cut during another.
    let left = console.data("computers/incoming/left");
    fs::create_dir(&left)?;
    fs::write(left.join("console.key"), "key")?;
    console.restarted()?;
    assert!(!left.exists());
    Ok(())
}

#[test]
fn a_computer_paired_again_keeps_its_games() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let game = console.add(&computer.id, &[game(1, "Racer")])?;

    // Known by its certificate, whatever its name.
    let renamed = console.pair("Tower", "A", None)?;
    assert_eq!((renamed.id, renamed.name.as_str()), (computer.id, "Tower"));
    // Installed anew, it has another certificate: the player says which one it is.
    let reinstalled = console.pair("Tower", "B", Some(computer.id))?;
    assert_eq!(reinstalled.id, computer.id);
    assert_eq!(console.library.computers()?.len(), 1);
    assert_eq!(console.entry(&game[0])?.computer, computer.id);
    assert_eq!(fs::read_dir(console.data("computers/incoming"))?.count(), 0);

    let other = console.pair("Laptop", "C", None)?;
    assert_ne!(other.id, computer.id);
    // One forgotten meanwhile is a new one.
    console.library.forget_computer(&other.id, |_| {})?;
    let anew = console.pair("Laptop", "C", Some(other.id))?;
    assert_ne!(anew.id, other.id);
    Ok(())
}

#[test]
fn the_new_address_of_a_computer_is_recorded_beside_the_rest() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let address = "[2001:db8::7]:47984".parse()?;
    console
        .library
        .set_computer_address(&computer.id, address)?;
    let expected = PairedComputer {
        address,
        ..computer
    };
    assert_eq!(console.library.computers()?, [expected]);

    let unknown = ComputerId::generate();
    let not_paired = console.library.set_computer_address(&unknown, address);
    assert!(matches!(not_paired, Err(Error::NotPaired)));
    Ok(())
}

#[test]
fn a_game_of_a_computer_is_a_game_of_the_library() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let with_cover = ComputerGame {
        cover: Some(PNG.to_vec()),
        ..game(7, "Star\u{202e} Racer")
    };
    let bad_cover = ComputerGame {
        cover: Some(b"<svg/>".to_vec()),
        ..game(8, "Desktop")
    };
    let added = console.add(&computer.id, &[with_cover, bad_cover])?;

    let console = console.restarted()?;
    let game = console.library.game(&added[0])?.ok_or("no game")?;
    assert_eq!(game.system, SystemId::Remote);
    assert_eq!(game.title, "Star Racer");
    assert_eq!(game.computer, Some(computer.id));
    assert_eq!((game.size, game.place), (0, Place::Console));
    assert_eq!(fs::read(game.cover.ok_or("no cover")?)?, PNG);
    assert!(game.files.is_some_and(|files| files.content.is_file()));
    assert_eq!(console.entry(&added[0])?.number, 7);
    let other = console.library.game(&added[1])?.ok_or("no game")?;
    assert_eq!(other.cover, None);

    assert!(console.library.remove(&added[0], |_| {})?);
    assert_eq!(console.library.computer_game(&added[0])?, None);
    assert_eq!(console.numbers(&computer.id)?, [8]);
    Ok(())
}

#[test]
fn adding_again_changes_nothing() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let games = [game(1, "Racer"), game(2, "Racer"), game(1, "Racer")];
    let added = console.add(&computer.id, &games)?;
    assert_eq!(added[0], added[2]);
    assert_ne!(added[0], added[1]);
    assert_eq!(console.add(&computer.id, &games)?, added);
    assert_eq!(console.library.games()?.len(), 2);

    // The same games of another computer are others.
    let other = console.pair("Laptop", "B", None)?;
    console.add(&other.id, &games)?;
    assert_eq!(console.library.games()?.len(), 4);

    let unknown = console.add(&ComputerId::generate(), &games);
    assert!(matches!(unknown, Err(Error::NotPaired)));
    Ok(())
}

#[test]
fn a_removed_game_added_again_has_its_history() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let player = console.library.create_profile("cat")?.id;
    let first = console.add(&computer.id, &[game(1, "Racer")])?[0];
    console.library.set_favourite(&player, &first, true)?;
    console.library.remove(&first, |_| {})?;

    // Its cover, and so its number, changed meanwhile.
    let again = console.add(&computer.id, &[game(5, "Racer")])?[0];
    assert_eq!(again, first);
    assert!(console.library.history(&player)?[&first].favourite);
    assert_eq!(console.entry(&first)?.number, 5);
    Ok(())
}

#[test]
fn a_game_is_followed_to_its_new_number() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let games = [game(1, "Racer"), game(2, "Twin"), game(3, "Gone")];
    let added = console.add(&computer.id, &games)?;

    let offered = [(10, "Racer"), (11, "Twin"), (12, "Twin"), (13, "New")];
    let follow = || {
        console
            .library
            .follow_computer_games(&computer.id, &offered)
    };
    assert_eq!(follow()?, [added[0]]);
    // Two have the title of the second, and none that of the third.
    assert_eq!(console.numbers(&computer.id)?, [2, 3, 10]);
    assert!(follow()?.is_empty());

    // The number it had is another game's now: both are in the library.
    let other = console.add(&computer.id, &[game(1, "Racer")])?;
    assert_ne!(other[0], added[0]);
    assert_eq!(console.numbers(&computer.id)?, [1, 2, 3, 10]);
    Ok(())
}

#[test]
fn an_entry_does_not_take_the_number_of_another() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    console.add(&computer.id, &[game(1, "Racer"), game(2, "Racer")])?;
    let changed = console
        .library
        .follow_computer_games(&computer.id, &[(2, "Racer")])?;
    assert_eq!(changed, []);
    assert_eq!(console.numbers(&computer.id)?, [1, 2]);
    Ok(())
}

#[test]
fn a_new_cover_takes_the_place_of_the_one_before() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let id = console.add(&computer.id, &[game(1, "Racer")])?[0];

    assert_eq!(console.library.set_computer_cover(&id, b"GIF89a")?, None);
    let game = console.library.set_computer_cover(&id, PNG)?;
    let cover = game.and_then(|game| game.cover).ok_or("no cover")?;
    assert_eq!(fs::read(cover)?, PNG);
    console.library.remove(&id, |_| {})?;
    assert_eq!(console.library.set_computer_cover(&id, PNG)?, None);
    Ok(())
}

#[test]
fn a_forgotten_computer_leaves_nothing() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let other = console.pair("Laptop", "B", None)?;
    let games = [game(1, "Racer"), game(2, "Puzzle")];
    let mut added = console.add(&computer.id, &games)?;
    let kept = console.add(&other.id, &games)?;

    let mut removed = Vec::new();
    let forgotten = console
        .library
        .forget_computer(&computer.id, |game| removed.push(game))?;
    assert!(forgotten);
    removed.sort_unstable_by_key(GameId::to_string);
    added.sort_unstable_by_key(GameId::to_string);
    assert_eq!(removed, added);
    assert!(!console.library.computer_dir(&computer.id).exists());
    assert_eq!(console.library.computers()?, [other]);
    let games = console.library.games()?;
    assert_eq!(games.len(), kept.len());
    assert!(games.iter().all(|game| kept.contains(&game.id)));
    assert!(!console.library.forget_computer(&computer.id, |_| {})?);
    Ok(())
}

#[test]
fn the_games_of_a_computer_whose_removal_was_interrupted_go() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    console.add(&computer.id, &[game(1, "Racer")])?;
    let incoming = console.data("computers/incoming");
    let place = console.library.computer_dir(&computer.id);
    fs::rename(place, incoming.join(computer.id.to_string()))?;

    let console = console.restarted()?;
    assert_eq!(console.library.games()?, []);
    assert_eq!(fs::read_dir(incoming)?.count(), 0);
    Ok(())
}

#[test]
fn an_unreadable_computer_keeps_its_games() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    console.add(&computer.id, &[game(1, "Racer")])?;
    let record = console.library.computer_dir(&computer.id);
    fs::write(record.join("computer.toml"), "name =")?;

    let console = console.restarted()?;
    assert_eq!(console.library.computers()?, []);
    assert_eq!(console.library.games()?.len(), 1);
    Ok(())
}

#[test]
fn a_lost_database_has_the_games_of_a_computer_again() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let with_cover = ComputerGame {
        cover: Some(PNG.to_vec()),
        ..game(7, "Racer")
    };
    let id = console.add(&computer.id, &[with_cover])?[0];
    let Console { dir, library } = console;
    drop(library);
    for file in fs::read_dir(dir.path().join("data/library"))? {
        let path = file?.path();
        if path.is_file() {
            fs::remove_file(path)?;
        }
    }

    let library = open(dir.path())?;
    let game = library.game(&id)?.ok_or("no game")?;
    assert_eq!(
        (game.title.as_str(), game.system),
        ("Racer", SystemId::Remote)
    );
    assert_eq!(game.computer, Some(computer.id));
    assert!(game.cover.is_some());
    Ok(())
}

#[test]
fn a_game_whose_files_a_power_cut_kept_from_the_library_is_completed() -> TestResult {
    let console = Console::new()?;
    let computer = console.pair("Desktop", "A", None)?;
    let id = console.add(&computer.id, &[game(1, "Racer")])?[0];
    let dir = console.data("library/games").join(id.to_string());
    fs::remove_dir_all(&dir)?;
    let console = console.restarted()?;
    assert_eq!(console.library.games()?, []);
    assert_eq!(console.add(&computer.id, &[game(1, "Racer")])?, [id]);
    Ok(())
}
