//! The saves that a player gives to an app, what the app proposes, and the earlier saves,
//! against real files.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hearth_games::{GameId, ProfileId, SystemId};
use hearth_library::{
    BroughtBack, CatalogueAddress, ChangedTogether, DISC_READER, EarlierSave, Error, FoundRecipe,
    Game, GamesDriveId, InstallProgress, Interrupt, Library, NotInstalled, OfferedGame, Place,
    Reason, RecipeOrigin, Refusal, ReplacedBy, Since,
};
use hearth_save::container::{self, Medium, Slots, Snapshot, Store};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

type Boxed = Box<dyn std::error::Error>;
type TestResult = Result<(), Boxed>;

const SYSTEMS: &[SystemId] = &[SystemId::Gba, SystemId::Gb];

/// The games of the console, each titled and filled with its name.
const GAMES: [&str; 5] = [
    "zinc.gba",
    "Amber.gba",
    "cobalt.gb",
    "never.gba",
    "other.nes",
];

/// What is installed under the id of the app.
#[derive(Clone, Copy, Debug)]
enum Program {
    /// An app that works with the saves of games.
    Editor,
    /// One that does not.
    Viewer,
    NetworkedApp,
    Game,
}

impl Program {
    fn as_toml(self) -> &'static str {
        match self {
            Self::Editor => "type = \"app\"\n[game_saves]\nsystems = [\"gba\", \"gb\"]",
            Self::Viewer => "type = \"app\"",
            Self::NetworkedApp => "type = \"app\"\nnetwork = true",
            Self::Game => "type = \"game\"",
        }
    }
}

struct Console {
    dir: TempDir,
    library: Library,
    player: ProfileId,
    app: GameId,
    sessions: std::cell::Cell<u32>,
}

fn open(data: &Path) -> Result<Library, Error> {
    Library::open(data, &data.join("catalog"), Path::new(DISC_READER))
}

fn id_of(file: &str) -> GameId {
    GameId::from_digest(Sha256::digest(file.as_bytes()).into())
}

fn content(save_ram: &[u8]) -> Snapshot {
    let mut content = Snapshot::default();
    content.update(Medium::SaveRam, save_ram);
    content.update(Medium::Rtc, b"clock");
    content
}

/// The save of 64 bytes that is all `value`.
fn save(value: u8) -> Vec<u8> {
    vec![value; 64]
}

impl Console {
    /// A console with the games, an app, and a save of the first three and of the last.
    fn new() -> Result<Self, Boxed> {
        let dir = tempfile::tempdir()?;
        let library = open(dir.path())?;
        let player = library.create_profile("cat")?.id;
        let console = Self {
            dir,
            library,
            player,
            app: GameId::of_recipe("example-boxes"),
            sessions: std::cell::Cell::new(0),
        };
        let drive = console.drive()?;
        for game in GAMES {
            fs::write(drive.join(game), game)?;
        }
        let interrupt = Interrupt::new();
        let contents = console
            .library
            .scan(
                &[drive],
                &[SystemId::Gba, SystemId::Gb, SystemId::Nes],
                &interrupt,
                |_| {},
            )?
            .ok_or("scan interrupted")?;
        let report = console
            .library
            .import(&contents.games, Place::Console, &interrupt, |_| {});
        assert_eq!(report.imported.len(), GAMES.len());
        console.install(1, RecipeOrigin::Drive)?;
        for (number, game) in GAMES.iter().enumerate() {
            if *game != "never.gba" {
                console.play(game, &save(u8::try_from(number)?))?;
            }
        }
        Ok(console)
    }

    fn drive(&self) -> std::io::Result<PathBuf> {
        let drive = self.dir.path().join("drive");
        fs::create_dir_all(&drive)?;
        Ok(drive)
    }

    /// Closes the library, does `work` in its data directory and opens it again.
    fn reopen_after(self, work: impl FnOnce(&Path) -> TestResult) -> Result<Self, Boxed> {
        let Self {
            dir,
            library,
            player,
            app,
            sessions,
        } = self;
        drop(library);
        work(dir.path())?;
        Ok(Self {
            library: open(dir.path())?,
            dir,
            player,
            app,
            sessions,
        })
    }

    /// Installs a version of the app from `origin`.
    fn install(&self, revision: u32, origin: RecipeOrigin) -> TestResult {
        let installed = self.try_install(Place::Console, revision, Program::Editor, origin)?;
        assert_eq!(
            installed.map_err(|error| format!("{error:?}"))?.id,
            self.app
        );
        Ok(())
    }

    /// What comes of the installation of `program` under the id of the app.
    fn try_install(
        &self,
        place: Place,
        revision: u32,
        program: Program,
        origin: RecipeOrigin,
    ) -> Result<Result<Game, NotInstalled>, Boxed> {
        let found = self.found(revision, program, origin)?;
        let interrupt = Interrupt::new();
        Ok(self
            .library
            .install_program(&found, &BTreeMap::new(), place, &interrupt, |_| {}))
    }

    /// The recipe of `program` under the id of the app, on a drive.
    fn found(
        &self,
        revision: u32,
        program: Program,
        origin: RecipeOrigin,
    ) -> Result<FoundRecipe, Boxed> {
        let drive = self.dir.path().join("recipes");
        fs::create_dir_all(&drive)?;
        let digest: String = Sha256::digest(b"boxes")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        fs::write(drive.join("boxes"), b"boxes")?;
        let recipe = format!(
            "format = 1\nid = \"example-boxes\"\nrevision = {revision}\ntitle = \"Example Boxes\"\n\
             version = \"1.0\"\nlicence = \"MIT\"\nsources = \"https://example.org/boxes\"\n\
             build = \"official\"\nexec = [\"{{program}}/boxes\"]\n{}\n\
             [[download]]\nurl = \"https://example.org/boxes\"\nsize = 5\nsha256 = \"{digest}\"\n\
             kind = \"file\"\nname = \"boxes\"\nexecutable = true\n",
            program.as_toml()
        );
        let mut archive = ZipWriter::new(File::create(drive.join("boxes.hearth-recipe"))?);
        archive.start_file("recipe.toml", SimpleFileOptions::default())?;
        archive.write_all(recipe.as_bytes())?;
        archive.finish()?;
        let mut found = self
            .library
            .scan(&[drive], &[SystemId::Native], &Interrupt::new(), |_| {})?
            .and_then(|mut contents| contents.recipes.pop())
            .ok_or("no recipe")?;
        found.origin = origin;
        Ok(found)
    }

    /// Saves `save_ram` as the player does in `game`.
    fn play(&self, game: &str, save_ram: &[u8]) -> TestResult {
        let dir = self
            .library
            .create_save_dir(&self.player, &id_of(game))?
            .ok_or("no such profile")?;
        Store::open(&dir)?.commit(&content(save_ram))?;
        Ok(())
    }

    fn save_dir(&self, game: &str) -> PathBuf {
        let saves = self.dir.path().join("saves");
        saves
            .join(self.player.to_string())
            .join(id_of(game).to_string())
    }

    /// The save memory of `game`, whose clock is still there.
    fn saved(&self, game: &str) -> Result<Vec<u8>, Boxed> {
        let Slots::Whole(content) = container::read(&self.save_dir(game)) else {
            return Err("no whole save".into());
        };
        assert_eq!(content.get(Medium::Rtc), Some(b"clock".as_slice()));
        Ok(content.get(Medium::SaveRam).ok_or("no save memory")?.into())
    }

    fn give(&self, games: &[&str]) -> Result<(), Error> {
        games.iter().try_for_each(|game| {
            self.library
                .give_game(&self.app, &self.player, &id_of(game), true)
        })
    }

    fn given(&self) -> Result<Vec<GameId>, Error> {
        let offered = self
            .library
            .games_for_app(&self.app, &self.player, SYSTEMS)?;
        let given = offered.into_iter().filter(|offered| offered.given);
        Ok(given.map(|offered| offered.game).collect())
    }

    /// Opens the app, which sees what was given to it.
    fn lend(&self) -> Result<(PathBuf, Vec<(GameId, PathBuf)>), Error> {
        self.sessions.set(self.sessions.get() + 1);
        let lent = self
            .dir
            .path()
            .join(format!("lent-{}", self.sessions.get()));
        let files = self
            .library
            .lend_saves(&self.app, &self.player, SYSTEMS, &lent)?;
        Ok((lent, files))
    }

    fn propose(&self, lent: &Path, saves: &[(&str, Vec<u8>)]) -> Result<(), Refusal> {
        let proposed: Vec<_> = saves
            .iter()
            .map(|(game, save)| (id_of(game), save.clone()))
            .collect();
        self.library
            .put_proposed_saves(&self.app, &self.player, lent, &proposed)
    }

    fn earlier(&self, game: &str) -> Result<Vec<EarlierSave>, Error> {
        self.library.earlier_saves(&self.player, &id_of(game))
    }

    fn bring_back(
        &self,
        game: &str,
        save: &EarlierSave,
        together: bool,
    ) -> Result<BroughtBack, Error> {
        self.library
            .bring_back(&self.player, &id_of(game), &save.id, together)
    }
}

/// What the app reads of a save.
fn seen(lent: &Path, game: &str) -> std::io::Result<Vec<u8>> {
    fs::read(
        lent.join("games")
            .join(id_of(game).to_string())
            .join("save"),
    )
}

fn offered(game: &str, given: bool, readable: bool) -> OfferedGame {
    OfferedGame {
        game: id_of(game),
        given,
        readable,
    }
}

fn kept(result: Result<(), Refusal>) -> TestResult {
    result.map_err(|refusal| refusal.as_str().into())
}

fn catalogue(address: &str) -> Result<RecipeOrigin, Boxed> {
    let address = CatalogueAddress::parse(address).ok_or("no address")?;
    Ok(RecipeOrigin::Catalogue(address))
}

#[test]
fn the_games_with_a_save_are_offered_by_title_and_none_is_given() -> TestResult {
    let console = Console::new()?;
    let list = || {
        console
            .library
            .games_for_app(&console.app, &console.player, SYSTEMS)
    };
    let all = |given: bool| {
        ["Amber.gba", "cobalt.gb", "zinc.gba"]
            .map(|game| offered(game, given && game == "cobalt.gb", true))
    };
    assert_eq!(list()?, all(false));
    console.give(&["cobalt.gb"])?;
    console.give(&["cobalt.gb"])?;
    assert_eq!(list()?, all(true));

    let other = console.library.create_profile("dog")?.id;
    let games = console
        .library
        .games_for_app(&console.app, &other, SYSTEMS)?;
    assert_eq!(games, []);

    console
        .library
        .give_game(&console.app, &console.player, &id_of("cobalt.gb"), false)?;
    assert_eq!(list()?, all(false));
    Ok(())
}

#[test]
fn only_a_game_of_the_library_is_given_and_only_to_an_app() -> TestResult {
    let console = Console::new()?;
    let library = &console.library;
    let (app, player, game) = (console.app, console.player, id_of("zinc.gba"));
    for (app, player, game) in [
        (id_of("cobalt.gb"), player, game),
        (id_of("absent"), player, game),
        (app, ProfileId::generate(), game),
        (app, player, id_of("absent")),
    ] {
        let given = library.give_game(&app, &player, &game, true);
        assert!(matches!(given, Err(Error::NotInLibrary)), "{given:?}");
        library.give_game(&app, &player, &game, false)?;
    }
    Ok(())
}

#[test]
fn what_is_given_goes_with_the_profile_the_app_and_its_origin() -> TestResult {
    let console = Console::new()?;
    let zinc = vec![id_of("zinc.gba")];
    console.give(&["zinc.gba"])?;
    console.install(2, RecipeOrigin::Drive)?;
    assert_eq!(console.given()?, zinc);
    let origin = catalogue("example.org/recipes")?;
    console.install(3, origin.clone())?;
    assert_eq!(console.given()?, []);

    console.give(&["zinc.gba"])?;
    console.install(4, origin.clone())?;
    assert_eq!(console.given()?, zinc);
    console.library.remove(&console.app, |_| {})?;
    assert_eq!(console.given()?, []);
    console.install(5, origin)?;
    assert_eq!(console.given()?, []);

    // The game can leave and come back, as its save does.
    console.give(&["zinc.gba"])?;
    console.library.remove(&id_of("zinc.gba"), |_| {})?;
    assert_eq!(console.given()?, []);
    assert_eq!(console.lend()?.1, []);

    console.library.create_profile("dog")?;
    assert!(console.library.remove_profile(&console.player)?);
    let Console { dir, library, .. } = console;
    drop(library);
    let database = rusqlite::Connection::open(dir.path().join("library/library.sqlite"))?;
    let rows: i64 = database.query_row("SELECT COUNT(*) FROM given_games", [], |row| row.get(0))?;
    assert_eq!(rows, 0);
    Ok(())
}

#[test]
fn what_is_given_does_not_pass_to_an_update_that_was_cut_short() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba"])?;
    let recipe = format!("library/games/{}/content/recipe.toml", console.app);
    // The new version is in place, and what tells its origin was not written.
    let console = console.reopen_after(|data| {
        let recipe = data.join(recipe);
        let updated = fs::read_to_string(&recipe)?.replace("revision = 1", "revision = 2");
        Ok(fs::write(recipe, updated)?)
    })?;
    let version = console.library.installed_program("example-boxes")?;
    assert_eq!(version.map(|(_, revision)| revision), Some(2));
    assert_eq!(console.given()?, []);
    Ok(())
}

#[test]
fn what_is_given_goes_with_the_drive_of_the_app() -> TestResult {
    let console = Console::new()?;
    let library = &console.library;
    let path = console.dir.path().join("second");
    fs::create_dir(&path)?;
    let id: GamesDriveId = "0c2ff6b7-4b1c-4e1a-9d2e-1f0a5c3b7d90".parse()?;
    assert!(library.add_drive(&id, &File::open(&path)?, "Fast 1 TB", 1_000)?);
    assert!(library.connect_drive(&id, &path, File::open(&path)?)?);
    assert!(library.remove(&console.app, |_| {})?);
    let installed =
        console.try_install(Place::Drive(id), 1, Program::Editor, RecipeOrigin::Drive)?;
    installed.map_err(|error| format!("{error:?}"))?;
    console.give(&["zinc.gba"])?;

    library.disconnect_drive(&id);
    assert_eq!(console.given()?, [id_of("zinc.gba")]);
    assert!(library.forget_drive(&id)?);
    console.install(1, RecipeOrigin::Drive)?;
    assert_eq!(console.given()?, []);
    Ok(())
}

#[test]
fn what_is_given_outlives_a_damaged_database() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba"])?;
    console.lend()?;
    let console = console.reopen_after(|data| {
        let path = data.join("library/library.sqlite");
        // An index that disagrees with its table is damage.
        Ok(rusqlite::Connection::open(path)?.execute_batch(
            "PRAGMA writable_schema = ON;
             UPDATE sqlite_schema SET sql = replace(sql, 'removed <> 0', 'removed <> 1')
                 WHERE name = 'removed_profiles';",
        )?)
    })?;
    let damaged = "library/library.sqlite.damaged-1";
    assert!(console.dir.path().join(damaged).exists());
    assert_eq!(console.given()?, [id_of("zinc.gba")]);
    // Nor is it forgotten that the app was opened with it.
    assert!(is_kept_from_others(&console, 2)?);
    Ok(())
}

#[test]
fn an_app_sees_only_copies_of_what_it_was_given() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "cobalt.gb", "never.gba", "other.nes"])?;
    let (lent, files) = console.lend()?;
    let games: Vec<_> = files.iter().map(|(game, _)| *game).collect();
    assert_eq!(games, [id_of("cobalt.gb"), id_of("zinc.gba")]);
    assert_eq!(fs::read_dir(lent.join("games"))?.count(), 2);
    for (game, path) in &files {
        let dir = lent.join("games").join(game.to_string());
        let name = path.file_name().ok_or("no name")?;
        assert_eq!(id_of(&fs::read_to_string(path)?), *game);
        assert_eq!(fs::read(dir.join("game").join(name))?, b"");
        assert_eq!(fs::read_dir(&dir)?.count(), 3);
    }
    assert_eq!(seen(&lent, "zinc.gba")?, save(0));
    let about = lent.join("games").join(id_of("cobalt.gb").to_string());
    assert_eq!(
        fs::read_to_string(about.join("about.toml"))?,
        "title = \"cobalt\"\nsystem = \"gb\"\n"
    );
    let again = console
        .library
        .lend_saves(&console.app, &console.player, SYSTEMS, &lent);
    assert!(again.is_err());
    Ok(())
}

/// Whether nothing that could send what the app read is installed in its place, now that
/// `revision` is the last one.
fn is_kept_from_others(console: &Console, revision: u32) -> Result<bool, Boxed> {
    let mut refused = 0;
    for program in [Program::NetworkedApp, Program::Game] {
        match console.try_install(Place::Console, revision, program, RecipeOrigin::Drive)? {
            Err(NotInstalled::Failed(Reason::NotInstalled)) => refused += 1,
            // The type of a program never changes.
            Ok(_) if matches!(program, Program::NetworkedApp) => return Ok(false),
            installed => return Err(format!("{program:?}: {installed:?}").into()),
        }
    }
    assert_eq!(refused, 2);
    Ok(true)
}

#[test]
fn no_update_can_send_what_an_app_read_in_saves() -> TestResult {
    let console = Console::new()?;
    let open_app = || {
        console
            .library
            .create_save_dir(&console.player, &console.app)?
            .ok_or("no such profile")
            .map_err(Boxed::from)
    };
    // Opened without a game, it has read nothing.
    assert_eq!(console.lend()?.1, []);
    open_app()?;
    assert!(!is_kept_from_others(&console, 2)?);
    console.install(3, RecipeOrigin::Drive)?;

    console.give(&["zinc.gba"])?;
    console.lend()?;
    assert!(is_kept_from_others(&console, 4)?);
    let home = open_app()?.join("home");
    fs::create_dir(&home)?;
    fs::write(home.join("boxes"), b"what it read")?;
    // Nor through a version that asks for no save any more, and is lent none.
    let viewer = console.try_install(Place::Console, 5, Program::Viewer, RecipeOrigin::Drive)?;
    viewer.map_err(|error| format!("{error:?}"))?;
    assert_eq!(console.given()?, [id_of("zinc.gba")]);
    assert_eq!(console.lend()?.1, []);
    assert!(is_kept_from_others(&console, 6)?);

    // Nor once it was removed, until its data is deleted.
    let library = &console.library;
    assert!(library.remove(&console.app, |_| {})?);
    assert!(is_kept_from_others(&console, 7)?);
    console.install(7, RecipeOrigin::Drive)?;
    assert!(is_kept_from_others(&console, 8)?);
    assert!(library.remove(&console.app, |_| {})?);
    assert!(library.delete_save(&console.player, &console.app)?);
    assert!(!is_kept_from_others(&console, 8)?);
    // What this one writes was read in no save.
    let home = open_app()?.join("home");
    fs::create_dir(&home)?;
    fs::write(home.join("films"), b"seen")?;
    assert!(!is_kept_from_others(&console, 9)?);
    Ok(())
}

#[test]
fn an_app_opened_while_its_update_is_prepared_keeps_what_it_read() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba"])?;
    let found = console.found(2, Program::NetworkedApp, RecipeOrigin::Drive)?;
    let mut lent = None;
    let installed = console.library.install_program(
        &found,
        &BTreeMap::new(),
        Place::Console,
        &Interrupt::new(),
        |progress| {
            if progress == InstallProgress::Assembling {
                lent = Some(console.lend());
            }
        },
    );
    assert_eq!(lent.ok_or("not opened")??.1.len(), 1);
    assert!(
        matches!(installed, Err(NotInstalled::Failed(Reason::NotInstalled))),
        "{installed:?}"
    );
    Ok(())
}

#[test]
fn what_an_app_read_in_saves_is_known_after_a_restart_and_goes_with_the_profile() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba"])?;
    console.lend()?;
    let console = console.reopen_after(|_| Ok(()))?;
    assert!(is_kept_from_others(&console, 2)?);
    console.library.create_profile("dog")?;
    assert!(console.library.remove_profile(&console.player)?);
    assert!(!is_kept_from_others(&console, 2)?);
    Ok(())
}

#[test]
fn an_app_that_hides_its_data_leaves_none_to_what_takes_its_place() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba"])?;
    console.lend()?;
    let data = console
        .library
        .create_save_dir(&console.player, &console.app)?
        .ok_or("no such profile")?;
    fs::create_dir_all(data.join("home/what it read"))?;
    assert!(console.library.remove(&console.app, |_| {})?);
    assert!(!is_kept_from_others(&console, 2)?);
    assert!(!data.exists());
    Ok(())
}

#[test]
fn a_save_that_is_not_whole_is_given_and_replaced_only_once_its_game_settled_it() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba"])?;
    let (open_before, _) = console.lend()?;
    let slot = console.save_dir("zinc.gba").join("save.1");
    fs::write(&slot, b"garbage")?;
    let games = console
        .library
        .games_for_app(&console.app, &console.player, SYSTEMS)?;
    assert!(
        games.contains(&offered("zinc.gba", true, false)),
        "{games:?}"
    );
    let (lent, files) = console.lend()?;
    assert_eq!(files.len(), 1);
    assert!(seen(&lent, "zinc.gba").is_err());
    let proposed = [("Amber.gba", save(11)), ("zinc.gba", save(10))];
    assert_eq!(
        console.propose(&open_before, &proposed),
        Err(Refusal::Changed)
    );
    assert_eq!(console.saved("Amber.gba")?, save(1));
    assert_eq!(fs::read(&slot)?, b"garbage");

    console.play("zinc.gba", &save(0))?;
    kept(console.propose(&open_before, &proposed))?;
    assert_eq!(console.saved("zinc.gba")?, save(10));
    Ok(())
}

#[test]
fn proposed_saves_are_put_in_place_and_seen() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba", "cobalt.gb"])?;
    let (lent, _) = console.lend()?;
    kept(console.propose(&lent, &[]))?;
    let proposed = [
        ("zinc.gba", save(10)),
        ("Amber.gba", save(11)),
        ("cobalt.gb", save(2)),
    ];
    // The second time, as after a restart of the shell that did not tell the app.
    for _ in 0..2 {
        kept(console.propose(&lent, &proposed))?;
        for (game, save) in &proposed {
            assert_eq!(console.saved(game)?, *save);
            assert_eq!(seen(&lent, game)?, *save);
        }
        assert_eq!(console.earlier("zinc.gba")?.len(), 1);
    }
    // The one that did not change was left alone.
    assert_eq!(console.earlier("cobalt.gb")?, []);
    assert!(!console.save_dir("cobalt.gb").join(".exchange").exists());
    Ok(())
}

#[test]
fn a_proposal_already_in_place_is_kept_though_the_app_does_not_see_it_yet() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba"])?;
    let (lent, _) = console.lend()?;
    let proposed = [("zinc.gba", save(10)), ("Amber.gba", save(11))];
    kept(console.propose(&lent, &proposed))?;
    for (game, before) in [("zinc.gba", 0), ("Amber.gba", 1)] {
        let copy = lent
            .join("games")
            .join(id_of(game).to_string())
            .join("save");
        fs::write(copy, save(before))?;
    }
    kept(console.propose(&lent, &proposed))?;
    assert_eq!(seen(&lent, "Amber.gba")?, save(11));
    kept(console.propose(&lent, &[("zinc.gba", save(20))]))?;
    assert_eq!(console.saved("zinc.gba")?, save(20));
    Ok(())
}

#[test]
fn a_proposal_with_one_save_that_is_refused_changes_nothing() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba"])?;
    let (lent, _) = console.lend()?;
    let refused = |other: (&str, Vec<u8>)| {
        let refusal = console.propose(&lent, &[("zinc.gba", save(10)), other]);
        assert_eq!(console.saved("zinc.gba")?, save(0));
        assert_eq!(seen(&lent, "zinc.gba")?, save(0));
        assert_eq!(console.earlier("zinc.gba")?, []);
        Ok::<_, Boxed>(refusal.err().map(Refusal::as_str))
    };
    assert_eq!(refused(("cobalt.gb", save(12)))?, Some("access"));
    // Given since the app was opened: it has not seen the save.
    console.give(&["cobalt.gb"])?;
    assert_eq!(refused(("cobalt.gb", save(12)))?, Some("access"));
    assert_eq!(refused(("absent", save(12)))?, Some("access"));
    assert_eq!(refused(("Amber.gba", vec![11; 63]))?, Some("size"));
    assert_eq!(refused(("Amber.gba", vec![11; 65]))?, Some("size"));
    assert_eq!(refused(("Amber.gba", vec![]))?, Some("size"));
    assert_eq!(refused(("zinc.gba", save(12)))?, Some("failed"));

    console.play("Amber.gba", &save(5))?;
    assert_eq!(refused(("Amber.gba", save(11)))?, Some("changed"));
    // Neither does the older save that the app has come back.
    assert_eq!(refused(("Amber.gba", save(1)))?, Some("changed"));
    assert_eq!(console.saved("Amber.gba")?, save(5));

    console.play("Amber.gba", &save(1))?;
    let large = File::create(console.save_dir("Amber.gba").join("large"))?;
    large.set_len(1 << 43)?;
    assert_eq!(refused(("Amber.gba", save(11)))?, Some("no-space"));
    fs::remove_file(console.save_dir("Amber.gba").join("large"))?;

    assert!(console.library.remove(&id_of("Amber.gba"), |_| {})?);
    assert!(
        console
            .library
            .delete_save(&console.player, &id_of("Amber.gba"))?
    );
    assert_eq!(refused(("Amber.gba", save(11)))?, Some("changed"));
    Ok(())
}

#[test]
fn a_save_taken_back_is_out_of_the_app_s_reach_at_once() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba"])?;
    let (lent, _) = console.lend()?;
    let zinc = id_of("zinc.gba");
    let library = &console.library;
    let given = |given| library.give_game(&console.app, &console.player, &zinc, given);
    let proposed = [("zinc.gba", save(10))];
    given(false)?;
    assert_eq!(console.propose(&lent, &proposed), Err(Refusal::Access));
    library.take_back(&lent, &zinc)?;
    library.take_back(&lent, &zinc)?;
    assert!(seen(&lent, "zinc.gba").is_err());
    // Given again, it is there the next time the app opens.
    given(true)?;
    assert_eq!(console.propose(&lent, &proposed), Err(Refusal::Access));
    assert_eq!(console.saved("zinc.gba")?, save(0));
    kept(console.propose(&lent, &[("Amber.gba", save(11))]))?;
    let (lent, _) = console.lend()?;
    kept(console.propose(&lent, &proposed))
}

#[test]
fn the_history_keeps_the_save_from_before_a_session_once() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba", "cobalt.gb"])?;
    let started = SystemTime::now();
    let (lent, _) = console.lend()?;
    for value in 10..30 {
        kept(console.propose(
            &lent,
            &[("zinc.gba", save(value)), ("Amber.gba", save(value))],
        ))?;
    }
    kept(console.propose(&lent, &[("zinc.gba", save(30)), ("cobalt.gb", save(30))]))?;
    let earlier = console.earlier("zinc.gba")?;
    let [only] = &earlier[..] else {
        return Err(format!("{earlier:?}").into());
    };
    assert_eq!(
        only.by,
        ReplacedBy::App {
            title: "Example Boxes".to_owned()
        }
    );
    let age = only.replaced.duration_since(started).unwrap_or_default();
    assert!(age.as_secs() < 3600);
    assert_eq!(only.since, Since::Unchanged);
    let with = |game: &str, title: &str| ChangedTogether {
        game: id_of(game),
        title: Some(title.to_owned()),
        since: Since::Unchanged,
    };
    let mut together = [with("Amber.gba", "Amber"), with("cobalt.gb", "cobalt")];
    together.sort_by_key(|other| other.game);
    assert_eq!(only.together, together);

    let (lent, _) = console.lend()?;
    kept(console.propose(&lent, &[("zinc.gba", save(40))]))?;
    let earlier = console.earlier("zinc.gba")?;
    assert_eq!(earlier.len(), 2);
    assert_eq!(
        (earlier[0].since, earlier[1].since),
        (Since::Unchanged, Since::Changed)
    );
    assert_eq!(earlier[0].together, []);
    Ok(())
}

#[test]
fn a_deleted_save_leaves_no_earlier_one_even_if_the_deletion_fails() -> TestResult {
    let console = Console::new()?;
    let history = console
        .dir
        .path()
        .join("history")
        .join(console.player.to_string())
        .join(id_of("zinc.gba").to_string());
    fs::create_dir_all(history.parent().ok_or("no parent")?)?;
    // It is moved like a directory, and not deleted as one.
    fs::write(&history, b"")?;
    let library = &console.library;
    assert!(library.remove(&id_of("zinc.gba"), |_| {})?);
    assert!(library.delete_save(&console.player, &id_of("zinc.gba"))?);
    assert!(!console.save_dir("zinc.gba").exists());
    assert!(!history.exists());
    Ok(())
}

#[test]
fn the_history_keeps_the_last_ten_saves() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba"])?;
    let (lent, _) = console.lend()?;
    kept(console.propose(&lent, &[("zinc.gba", save(100)), ("Amber.gba", save(100))]))?;
    for value in 101..111 {
        let (lent, _) = console.lend()?;
        kept(console.propose(&lent, &[("zinc.gba", save(value))]))?;
    }
    let earlier = console.earlier("zinc.gba")?;
    assert_eq!(earlier.len(), 10);
    let oldest = earlier.last().ok_or("no history")?;
    assert_eq!(
        console.bring_back("zinc.gba", oldest, true)?,
        BroughtBack::Done(vec![id_of("zinc.gba")])
    );
    assert_eq!(console.saved("zinc.gba")?, save(100));
    assert_eq!(console.earlier("zinc.gba")?.len(), 10);
    assert_eq!(
        console.bring_back("zinc.gba", oldest, true)?,
        BroughtBack::Gone
    );
    // The one from before the first session is no longer there to come back with the other.
    let other = &console.earlier("Amber.gba")?[0];
    assert_eq!(other.together[0].since, Since::Gone);
    assert_eq!(
        console.bring_back("Amber.gba", other, true)?,
        BroughtBack::Done(vec![id_of("Amber.gba")])
    );
    assert_eq!(console.saved("Amber.gba")?, save(1));
    assert_eq!(console.saved("zinc.gba")?, save(100));
    Ok(())
}

#[test]
fn saves_changed_together_come_back_together_and_can_go_forward_again() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba", "cobalt.gb"])?;
    let (lent, _) = console.lend()?;
    // Moved from one game to another, then to a third.
    kept(console.propose(&lent, &[("zinc.gba", save(10)), ("Amber.gba", save(11))]))?;
    kept(console.propose(&lent, &[("Amber.gba", save(21)), ("cobalt.gb", save(22))]))?;
    let earlier = console.earlier("cobalt.gb")?;
    let brought = console.bring_back("cobalt.gb", &earlier[0], true)?;
    let BroughtBack::Done(mut games) = brought else {
        return Err(format!("{brought:?}").into());
    };
    assert_eq!(games.remove(0), id_of("cobalt.gb"));
    assert_eq!(games.len(), 2);
    for (value, game) in GAMES[..3].iter().enumerate() {
        assert_eq!(console.saved(game)?, save(u8::try_from(value)?));
    }
    // The app has not seen these.
    let proposed = [("zinc.gba", save(30))];
    assert_eq!(console.propose(&lent, &proposed), Err(Refusal::Changed));

    let earlier = console.earlier("Amber.gba")?;
    assert_eq!(earlier.len(), 2);
    assert_eq!(earlier[0].by, ReplacedBy::EarlierSave);
    assert_eq!(earlier[0].together.len(), 2);
    console.bring_back("Amber.gba", &earlier[0], true)?;
    for (game, value) in [("zinc.gba", 10), ("Amber.gba", 21), ("cobalt.gb", 22)] {
        assert_eq!(console.saved(game)?, save(value));
    }
    Ok(())
}

#[test]
fn a_game_played_since_is_told_and_one_save_can_come_back_alone() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba", "Amber.gba"])?;
    let (lent, _) = console.lend()?;
    kept(console.propose(&lent, &[("zinc.gba", save(10)), ("Amber.gba", save(11))]))?;
    let since = || -> Result<_, Error> {
        let earlier = console.earlier("zinc.gba")?;
        Ok((earlier[0].since, earlier[0].together[0].since))
    };
    // Opened without a new save: only its clock moved.
    let mut opened = content(&save(11));
    opened.update(Medium::Rtc, b"later");
    let amber = console.save_dir("Amber.gba");
    Store::open(&amber)?.commit(&opened)?;
    assert_eq!(since()?, (Since::Unchanged, Since::Unchanged));
    console.play("Amber.gba", &save(50))?;
    assert_eq!(since()?, (Since::Unchanged, Since::Changed));
    fs::write(amber.join("save.0"), b"garbage")?;
    assert_eq!(since()?, (Since::Unchanged, Since::Changed));

    let earlier = &console.earlier("zinc.gba")?[0];
    assert_eq!(
        console.bring_back("zinc.gba", earlier, true)?,
        BroughtBack::Unsettled(id_of("Amber.gba"))
    );
    assert_eq!(console.saved("zinc.gba")?, save(10));
    let alone = BroughtBack::Done(vec![id_of("zinc.gba")]);
    for _ in 0..2 {
        assert_eq!(console.bring_back("zinc.gba", earlier, false)?, alone);
        assert_eq!(console.saved("zinc.gba")?, save(0));
        assert_eq!(console.earlier("zinc.gba")?.len(), 2);
    }
    Ok(())
}

#[test]
fn the_history_of_a_store_is_no_earlier_save_of_an_exchange() -> TestResult {
    let console = Console::new()?;
    console.give(&["zinc.gba"])?;
    let history = console
        .dir
        .path()
        .join("history")
        .join(console.player.to_string())
        .join(id_of("zinc.gba").to_string());
    fs::create_dir_all(history.join("4/folders/slots"))?;
    fs::write(
        history.join("4/replaced.json"),
        r#"{"from":"console","replaced":1,"places":{"slots":"game/slots"}}"#,
    )?;
    fs::create_dir(history.join("7"))?;
    assert_eq!(console.earlier("zinc.gba")?, []);
    let (lent, _) = console.lend()?;
    kept(console.propose(&lent, &[("zinc.gba", save(10))]))?;
    assert_eq!(console.earlier("zinc.gba")?.len(), 1);
    assert!(history.join("8/folders/save/save.0").exists());
    Ok(())
}
