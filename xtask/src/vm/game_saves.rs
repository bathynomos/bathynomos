//! What an app that works with the saves of games leaves on the console, exported from the guest
//! as it powers off: its own account of what it saw and was answered, and the saves with their
//! history.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use hearth_games::{GameId, ProfileId, SystemId};
use hearth_library::{DISC_READER, Library, OfferedGame, ReplacedBy};
use hearth_test_save::{KEPT_TOKEN, Pocket, TOKEN, saved_ram};

use super::save::Save;
use super::scenario::SAVES_POWER_CUTS;

/// The games that the player gives to the app, the first of which has the token at first, and the
/// one that it does not.
const GIVEN: [&str; 2] = ["First game", "Second game"];
const NOT_GIVEN: &str = "Third game";
const APP: &str = "Test exchange";

/// What the app must have logged of the first boot, up to its second opening: both saves changed;
/// the player brought the earlier ones back; then took the second game back, whose save goes at
/// once; and gave it again, so that the app opens on the saves that came back.
const FIRST_BOOT: &str = "\
opened
sees\tFirst game\t0\tmoved by an app
sees\tSecond game\t0\t
kept
sees\tFirst game\t1\t
sees\tSecond game\t1\tmoved by an app
refused changed
sees\tFirst game\t1\t
sees\tSecond game\t1\tmoved by an app
looked
sees\tFirst game\t1\t
sees\tSecond game
refused access
sees\tFirst game\t1\t
sees\tSecond game
opened
sees\tFirst game\t0\tmoved by an app
sees\tSecond game\t0\t
";

/// Checks what the scenario left in `data`, a copy of the player's data.
pub fn check(data: &Path) -> Result<()> {
    // The catalog only names games on their way in.
    let library = Library::open(data, &data.join("catalog"), Path::new(DISC_READER))
        .context("failed to open the exported library")?;
    let profiles = library.profiles()?;
    let [profile] = profiles.as_slice() else {
        bail!("the console has {} profiles, expected one", profiles.len());
    };
    let games = library.games()?;
    let id_of = |title: &str| -> Result<GameId> {
        let game = games.iter().find(|game| game.title == title);
        Ok(game
            .with_context(|| format!("{title} is not on the console"))?
            .id)
    };
    let app = id_of(APP)?;
    let given = [id_of(GIVEN[0])?, id_of(GIVEN[1])?];
    let not_given = id_of(NOT_GIVEN)?;
    let console = Console {
        data,
        library,
        profile: profile.id,
    };

    let log = console.save_dir(&app).join("home/exchanges");
    let log =
        fs::read_to_string(&log).with_context(|| format!("failed to read {}", log.display()))?;
    let moves = check_log(&log)?;

    for (game, (title, pocket)) in given.iter().zip(GIVEN.into_iter().zip(pockets(moves))) {
        // Once before the app had its save, and once after the last power cut.
        console.check_save(game, &pocket, 2).context(title)?;
    }
    let untouched = Pocket {
        token: KEPT_TOKEN.to_owned(),
        moves: 0,
    };
    console
        .check_save(&not_given, &untouched, 1)
        .context(NOT_GIVEN)?;

    let offered = console
        .library
        .games_for_app(&app, &console.profile, &[SystemId::Gba])?;
    let expected =
        [(given[0], true), (given[1], true), (not_given, false)].map(|(game, given)| OfferedGame {
            game,
            given,
            readable: true,
        });
    ensure!(
        offered == expected,
        "the app has {offered:?}, expected {expected:?}"
    );

    console.check_history(&given[0], &given[1])?;
    console.check_history(&given[1], &given[0])?;
    let history = console
        .library
        .earlier_saves(&console.profile, &not_given)?;
    ensure!(
        history.is_empty(),
        "{NOT_GIVEN} has earlier saves: {history:?}"
    );
    Ok(())
}

/// What the two games have after `moves` moves: each takes the token to the other game.
fn pockets(moves: u32) -> [Pocket; 2] {
    let is_back = moves.is_multiple_of(2);
    [is_back, !is_back].map(|has_token| Pocket {
        token: if has_token { TOKEN } else { "" }.to_owned(),
        moves,
    })
}

/// Checks the account of the app, and returns the moves of the saves that it saw last.
///
/// Whatever the instant of a power cut, the app finds next either the saves that it last knew to
/// be kept or those of the proposal after, both from the same one.
fn check_log(log: &str) -> Result<u32> {
    let after_cuts = log.strip_prefix(FIRST_BOOT).with_context(|| {
        format!("the app logged of the first boot {log:?}, expected {FIRST_BOOT:?}")
    })?;
    let mut lines = after_cuts.lines();
    let mut moves = 0;
    let mut kept = 0;
    let mut cuts = 0;
    while let Some(event) = lines.next() {
        let seen = [lines.next(), lines.next()].map(Option::unwrap_or_default);
        let is_seen = |moves| {
            GIVEN.iter().zip(pockets(moves)).zip(seen).all(
                |((title, Pocket { token, moves }), line)| {
                    line == format!("sees\t{title}\t{moves}\t{token}")
                },
            )
        };
        let is_next = is_seen(moves + 1);
        match event {
            "kept" if is_next => kept += 1,
            "opened" => {
                ensure!(
                    is_next || is_seen(moves),
                    "after the saves of move {moves} and a power cut, the app saw {seen:?}"
                );
                ensure!(kept > 0, "no save was kept before a power cut");
                kept = 0;
                cuts += 1;
            }
            _ => bail!("after move {moves}, the app logged {event:?}, then saw {seen:?}"),
        }
        moves += u32::from(is_next);
    }
    ensure!(
        cuts == SAVES_POWER_CUTS,
        "the app was opened after {cuts} power cuts of {SAVES_POWER_CUTS}"
    );
    ensure!(kept == 0, "the app went on after the last power cut");
    Ok(moves)
}

/// The exported data of the one player.
struct Console<'a> {
    data: &'a Path,
    library: Library,
    profile: ProfileId,
}

impl Console<'_> {
    fn save_dir(&self, game: &GameId) -> PathBuf {
        self.data
            .join("saves")
            .join(self.profile.to_string())
            .join(game.to_string())
    }

    /// Checks that the save of `game` holds `pocket`, that the game found it there when it last
    /// started, and that it did `starts` times.
    fn check_save(&self, game: &GameId, pocket: &Pocket, starts: u32) -> Result<()> {
        let save_dir = self.save_dir(game);
        Save::read(&save_dir)?.check(starts, 0)?;
        let ram = saved_ram(&save_dir).context("there is no save")?;
        for (what, there) in [
            ("the save holds", Pocket::held(&ram)),
            ("the game found", Pocket::found(&ram)),
        ] {
            ensure!(
                there.as_ref() == Some(pocket),
                "{what} {there:?}, expected {pocket:?}"
            );
        }
        Ok(())
    }

    /// Checks that `game` has an earlier save from before each session of the app, and from before
    /// the player brought one back, each with that of `other`.
    fn check_history(&self, game: &GameId, other: &GameId) -> Result<()> {
        let history = self.library.earlier_saves(&self.profile, game)?;
        let by_app = || ReplacedBy::App {
            title: APP.to_owned(),
        };
        // The newest first. The app changed the saves in the boot of each power cut.
        let mut expected = vec![by_app(); SAVES_POWER_CUTS];
        expected.extend([ReplacedBy::EarlierSave, by_app()]);
        let found: Vec<_> = history.iter().map(|save| save.by.clone()).collect();
        ensure!(
            found == expected,
            "the saves of {game} were replaced by {found:?}, expected {expected:?}"
        );
        for save in &history {
            let together: Vec<_> = save.together.iter().map(|changed| changed.game).collect();
            ensure!(
                together == [*other],
                "a save of {game} changed with those of {together:?}, expected {other}"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fmt::Write as _;
    use std::fs::File;
    use std::io::Write as _;

    use hearth_library::{Interrupt, Place};
    use hearth_save::container::{Medium, Snapshot, Store};
    use sha2::{Digest as _, Sha256};
    use tempfile::TempDir;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    const RECIPE: &str = include_str!("../../../tests/program/exchange.toml");
    const SYSTEMS: &[SystemId] = &[SystemId::Gba];

    /// A console that goes through the scenario with the library alone: the test does what the
    /// shell, the games and the app do with it.
    struct Played {
        dir: TempDir,
        library: Library,
        profile: ProfileId,
        app: GameId,
        /// In the order of their titles, the last not given to the app.
        games: [GameId; 3],
        log: String,
        openings: u32,
    }

    /// Starts a game as the test ROM does, whose first save has `token`.
    fn play(save_dir: &Path, token: &str) -> Result<()> {
        let mut ram = saved_ram(save_dir).unwrap_or_else(|| {
            let mut ram = vec![0; 1024];
            ram[..4].copy_from_slice(b"HRTH");
            let token = token.to_owned();
            Pocket { token, moves: 0 }.put(&mut ram);
            ram
        });
        ram[4] += 1;
        ram.copy_within(16..36, 36);
        let mut content = Snapshot::default();
        content.update(Medium::SaveRam, &ram);
        Store::open(save_dir)?.commit(&content)
    }

    /// What a console that went through the scenario leaves.
    struct Left {
        data: TempDir,
        /// The save directories of the games, in the order of their titles.
        saves: [PathBuf; 3],
    }

    impl Left {
        fn failure(&self) -> String {
            check(self.data.path())
                .err()
                .map(|error| format!("{error:#}"))
                .unwrap_or_default()
        }
    }

    impl Played {
        /// The console once the games were played, the app installed, and two games given to it.
        fn new() -> Result<Self> {
            let dir = tempfile::tempdir()?;
            let library = Library::open(dir.path(), dir.path(), Path::new(DISC_READER))?;
            let profile = library.create_profile("cat")?.id;
            let drive = dir.path().join("drive");
            fs::create_dir(&drive)?;
            let titles = [GIVEN[0], GIVEN[1], NOT_GIVEN];
            for title in titles {
                fs::write(drive.join(format!("{title}.gba")), title)?;
            }
            let program = b"a program";
            let digest = Sha256::digest(program)
                .iter()
                .fold(String::new(), |mut digest, byte| {
                    let _ = write!(digest, "{byte:02x}");
                    digest
                });
            fs::write(drive.join("hearth-test-program"), program)?;
            let mut recipe = ZipWriter::new(File::create(drive.join("app.hearth-recipe"))?);
            recipe.start_file("recipe.toml", SimpleFileOptions::default())?;
            write!(
                recipe,
                "{RECIPE}\n[[download]]\nurl = \"https://example.org/hearth-test-program\"\n\
                 size = {}\nsha256 = \"{digest}\"\nkind = \"file\"\n\
                 name = \"hearth-test-program\"\nexecutable = true\n",
                program.len()
            )?;
            recipe.finish()?;

            let interrupt = Interrupt::new();
            let systems = [SystemId::Gba, SystemId::Native];
            let contents = library
                .scan(&[drive], &systems, &interrupt, |_| {})?
                .context("the scan was interrupted")?;
            library.import(&contents.games, Place::Console, &interrupt, |_| {});
            let recipe = contents.recipes.first().context("no recipe was found")?;
            let app = library
                .install_program(recipe, &BTreeMap::new(), Place::Console, &interrupt, |_| {})
                .map_err(|error| anyhow::anyhow!("{error:?}"))?
                .id;
            let mut games = library.games()?;
            games.retain(|game| game.system == SystemId::Gba);
            games.sort_by(|one, other| one.title.cmp(&other.title));
            let games: Vec<GameId> = games.iter().map(|game| game.id).collect();
            let games = <[GameId; 3]>::try_from(games)
                .map_err(|games| anyhow::anyhow!("the console has {games:?}"))?;

            let console = Self {
                dir,
                library,
                profile,
                app,
                games,
                log: String::new(),
                openings: 0,
            };
            for (game, token) in games.iter().zip([TOKEN, "", KEPT_TOKEN]) {
                let save_dir = console.library.create_save_dir(&profile, game)?;
                play(&save_dir.context("the profile is gone")?, token)?;
            }
            for game in &games[..2] {
                console.library.give_game(&app, &profile, game, true)?;
            }
            Ok(console)
        }

        fn open_app(&mut self) -> Result<PathBuf> {
            self.openings += 1;
            let lent = self.dir.path().join(format!("lent-{}", self.openings));
            self.library
                .lend_saves(&self.app, &self.profile, SYSTEMS, &lent)?;
            self.look(&lent, "opened")?;
            Ok(lent)
        }

        fn copy(lent: &Path, game: &GameId) -> PathBuf {
            lent.join("games").join(game.to_string()).join("save")
        }

        fn look(&mut self, lent: &Path, event: &str) -> Result<()> {
            writeln!(self.log, "{event}")?;
            for (game, title) in self.games.iter().zip(GIVEN) {
                match fs::read(Self::copy(lent, game)) {
                    Ok(save) => {
                        let Pocket { token, moves } = Pocket::held(&save).context("no save")?;
                        writeln!(self.log, "sees\t{title}\t{moves}\t{token}")?;
                    }
                    Err(_) => writeln!(self.log, "sees\t{title}")?,
                }
            }
            Ok(())
        }

        /// Puts in place what the app proposes from the saves with `moves`, without telling it.
        fn put_next(&self, lent: &Path, moves: u32) -> Result<(), &'static str> {
            let mut proposed = Vec::new();
            for (game, pocket) in self.games.iter().zip(pockets(moves + 1)) {
                let mut save = vec![0; 1024];
                if let Ok(copy) = fs::read(Self::copy(lent, game)) {
                    save = copy;
                }
                pocket.put(&mut save);
                proposed.push((*game, save));
            }
            self.library
                .put_proposed_saves(&self.app, &self.profile, lent, &proposed)
                .map_err(|refusal| refusal.as_str())
        }

        fn propose(&mut self, lent: &Path, moves: u32) -> Result<()> {
            let answer = match self.put_next(lent, moves) {
                Ok(()) => "kept".to_owned(),
                Err(reason) => format!("refused {reason}"),
            };
            self.look(lent, &answer)
        }

        /// Goes through the scenario. A power cut comes after a save that the app was not told
        /// of, when `is_late`.
        fn play_scenario(mut self, is_late: [bool; SAVES_POWER_CUTS]) -> Result<Left> {
            let [first, second, _] = self.games;
            let lent = self.open_app()?;
            self.propose(&lent, 0)?;
            let earlier = self.library.earlier_saves(&self.profile, &first)?;
            let earlier = earlier.first().context("no earlier save")?.id;
            self.library
                .bring_back(&self.profile, &first, &earlier, true)?;
            self.propose(&lent, 1)?;
            self.library
                .give_game(&self.app, &self.profile, &second, false)?;
            self.library.take_back(&lent, &second)?;
            self.look(&lent, "looked")?;
            self.propose(&lent, 1)?;
            self.library
                .give_game(&self.app, &self.profile, &second, true)?;

            let mut lent = self.open_app()?;
            let mut moves = 0;
            for is_late in is_late {
                self.propose(&lent, moves)?;
                moves += 1;
                if is_late {
                    self.put_next(&lent, moves)
                        .map_err(|reason| anyhow::anyhow!(reason))?;
                    moves += 1;
                }
                lent = self.open_app()?;
            }
            for game in [first, second] {
                play(&self.save_dir(&game), "")?;
            }
            let home = self.save_dir(&self.app).join("home");
            fs::create_dir_all(&home)?;
            fs::write(home.join("exchanges"), &self.log)?;
            Ok(Left {
                saves: self.games.map(|game| self.save_dir(&game)),
                data: self.dir,
            })
        }

        fn save_dir(&self, game: &GameId) -> PathBuf {
            let saves = self.dir.path().join("saves");
            saves.join(self.profile.to_string()).join(game.to_string())
        }
    }

    #[test]
    fn the_scenario_leaves_what_is_expected_of_it() -> Result<()> {
        for is_late in [[false; 3], [true, false, true], [false, true, false]] {
            let left = Played::new()?.play_scenario(is_late)?;
            assert_eq!(left.failure(), "", "{is_late:?}");
        }
        Ok(())
    }

    #[test]
    fn a_save_that_is_not_what_the_app_left_fails() -> Result<()> {
        let left = Played::new()?.play_scenario([false; 3])?;
        let [first, _, third] = &left.saves;
        play(third, "")?;
        assert!(left.failure().contains("2 starts, expected 1"));
        fs::remove_dir_all(third)?;
        assert!(left.failure().starts_with(NOT_GIVEN));
        fs::remove_dir_all(first)?;
        assert!(left.failure().starts_with(GIVEN[0]));
        Ok(())
    }

    /// What the app sees in both games after `moves` moves.
    fn seen(moves: u32) -> String {
        let mut lines = String::new();
        for (title, Pocket { token, moves }) in GIVEN.iter().zip(pockets(moves)) {
            let _ = writeln!(lines, "sees\t{title}\t{moves}\t{token}");
        }
        lines
    }

    /// The account of a run in which `after_cuts` follows the first boot.
    fn account(after_cuts: &[(&str, u32)]) -> String {
        let mut log = FIRST_BOOT.to_owned();
        for (event, moves) in after_cuts {
            let _ = write!(log, "{event}\n{}", seen(*moves));
        }
        log
    }

    #[test]
    fn a_power_cut_leaves_the_last_saves_kept_or_the_next_ones() -> Result<()> {
        let run = |first| {
            account(&[
                ("kept", 1),
                ("kept", 2),
                ("opened", first),
                ("kept", first + 1),
                ("opened", first + 1),
                ("kept", first + 2),
                ("opened", first + 3),
            ])
        };
        assert_eq!(check_log(&run(2))?, 5);
        assert_eq!(check_log(&run(3))?, 6);
        for (first, reason) in [(1, "a save that was kept is lost"), (4, "one too many")] {
            assert!(check_log(&run(first)).is_err(), "{reason}");
        }
        Ok(())
    }

    #[test]
    fn saves_of_two_moves_fail() {
        let whole = account(&[
            ("kept", 1),
            ("opened", 1),
            ("kept", 2),
            ("opened", 2),
            ("kept", 3),
            ("opened", 3),
        ]);
        assert!(check_log(&whole).is_ok());
        for (line, other) in [
            (
                "sees\tSecond game\t3\tmoved by an app",
                "sees\tSecond game\t2\t",
            ),
            (
                "sees\tSecond game\t3\tmoved by an app",
                "sees\tThird game\t3\t",
            ),
            (
                "kept\nsees\tFirst game\t3",
                "refused failed\nsees\tFirst game\t3",
            ),
            ("opened\nsees\tFirst game\t3\t\n", ""),
            ("looked", "opened"),
        ] {
            let changed = whole.replace(line, other);
            assert_ne!(changed, whole);
            assert!(check_log(&changed).is_err(), "{line:?} as {other:?}");
        }
        assert!(check_log(FIRST_BOOT).is_err(), "no power was cut");
    }
}
