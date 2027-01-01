//! The record of achievements, against a real database. The lists are made up.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use bathynomos_achievements::talk::{self, SignedIn, Toward, Unlock};
use bathynomos_achievements::watch::Session;
use bathynomos_games::{GameId, ProfileId, SystemId};
use bathynomos_library::{
    AchievementCount, AchievementProgress, AchievementState, Error, GameTypes, Interrupt, Library,
    Place,
};
use rusqlite::Connection;
use sha2::Digest as _;
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A console with profiles that play the games `a`, `b` and `c`, whose digests are `da`,
/// `db` and `dc`.
struct Console {
    dir: TempDir,
    library: Library,
}

impl Console {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let library = open(dir.path())?;
        let console = Self { dir, library };
        console.import(&["a", "b", "c"])?;
        for game in ["a", "b", "c"] {
            console.identify(game, &format!("d{game}"))?;
        }
        Ok(console)
    }

    fn import(&self, games: &[&str]) -> TestResult {
        let drive = tempfile::tempdir()?;
        for game in games {
            fs::write(drive.path().join(format!("{game}.gba")), game)?;
        }
        let interrupt = Interrupt::new();
        let contents = self
            .library
            .scan(
                &[drive.path().to_owned()],
                &GameTypes::known(&[SystemId::Gba]),
                &interrupt,
                |_| {},
            )?
            .ok_or("scan interrupted")?;
        let report = self
            .library
            .import(&contents.games, Place::Console, &interrupt, |_| {});
        assert_eq!(report.imported.len(), games.len());
        Ok(())
    }

    fn identify(&self, game: &str, digest: &str) -> TestResult {
        assert!(
            self.library
                .set_achievement_digest(&id_of(game), Some(digest))?
        );
        Ok(())
    }

    /// A new profile that turned achievements on, signed in as `user`.
    fn player(&self, user: &str) -> Result<ProfileId, Error> {
        let profile = self.library.create_profile("cat")?.id;
        assert!(self.library.show_achievements(&profile, true)?);
        assert!(
            self.library
                .sign_in_achievements(&profile, &signed_in(user))?
        );
        Ok(profile)
    }

    /// Stores what the service answers `user` for a game: a list of `ids`.
    fn store(
        &self,
        profile: &ProfileId,
        user: &str,
        digest: &str,
        ids: &[u32],
        unlocked: &[u32],
    ) -> Result<bool, Error> {
        self.library
            .store_achievements(profile, user, &list(digest, ids, unlocked), at(1_000))
    }

    /// The ids and the states of the achievements of a game.
    fn states(
        &self,
        profile: &ProfileId,
        game: &str,
    ) -> Result<Vec<(u32, AchievementState)>, Box<dyn std::error::Error>> {
        let achievements = self.library.achievements(profile, &id_of(game))?;
        Ok(achievements
            .iter()
            .map(|achievement| Ok((achievement.id.parse()?, achievement.state)))
            .collect::<Result<_, std::num::ParseIntError>>()?)
    }

    fn watched(&self, profile: &ProfileId, game: &str) -> Result<Vec<u32>, Error> {
        let list = self.library.achievements_to_watch(profile, &id_of(game))?;
        Ok(list.map_or(Vec::new(), |(_, list)| {
            list.achievements.iter().map(|watched| watched.id).collect()
        }))
    }

    fn unlock(
        &self,
        profile: &ProfileId,
        user: &str,
        digest: &str,
        unlocked: &[(u32, u64)],
    ) -> Result<Vec<u32>, Box<dyn std::error::Error>> {
        let new = self
            .library
            .record_unlocks(profile, &session(user, digest), unlocked)?;
        Ok(new
            .iter()
            .map(|achievement| achievement.id.parse())
            .collect::<Result<_, _>>()?)
    }

    fn waiting(&self, profile: &ProfileId) -> Result<Vec<u32>, Error> {
        let unlocks = self.library.unlocks_to_send(profile)?;
        Ok(unlocks.iter().map(|unlock| unlock.achievement).collect())
    }

    fn to_fetch(&self, profile: &ProfileId, now: u64) -> Result<Vec<String>, Error> {
        self.library
            .achievement_lists_to_fetch(profile, at(now), DAY)
    }

    /// Closes the library, runs `sql` on its database, and opens it again.
    fn reopen_after(self, sql: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let Self { dir, library } = self;
        drop(library);
        Connection::open(dir.path().join("library/library.sqlite"))?.execute_batch(sql)?;
        let library = open(dir.path())?;
        Ok(Self { dir, library })
    }

    /// The rows of a table, in a copy: the library has its database to itself.
    fn rows(&self, table: &str) -> Result<i64, Box<dyn std::error::Error>> {
        let copy = tempfile::tempdir()?;
        for name in ["library.sqlite", "library.sqlite-wal"] {
            fs::copy(
                self.dir.path().join("library").join(name),
                copy.path().join(name),
            )?;
        }
        let database = Connection::open(copy.path().join("library.sqlite"))?;
        Ok(
            database.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?,
        )
    }
}

fn open(data: &Path) -> Result<Library, Error> {
    Library::open(
        data,
        &data.join("catalog"),
        Path::new(bathynomos_library::DISC_READER),
    )
}

fn id_of(content: &str) -> GameId {
    GameId::from_digest(sha2::Sha256::digest(content.as_bytes()).into())
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn session(user: &str, digest: &str) -> Session {
    Session {
        user: user.to_owned(),
        digest: digest.to_owned(),
    }
}

fn signed_in(user: &str) -> SignedIn {
    SignedIn {
        user: user.to_owned(),
        name: format!("{user} the Player"),
        token: format!("secret-{user}"),
    }
}

fn list(digest: &str, ids: &[u32], unlocked: &[u32]) -> talk::Game {
    talk::Game {
        digest: digest.to_owned(),
        achievements: ids
            .iter()
            .map(|&id| talk::Achievement {
                id,
                title: format!("Title {id}"),
                description: format!("Description {id}"),
                condition: format!("0xH0010={id}"),
                picture: format!("p{id}"),
                toward: None,
            })
            .collect(),
        unlocked: unlocked.to_vec(),
    }
}

fn count(unlocked: u32, total: u32) -> AchievementCount {
    AchievementCount { unlocked, total }
}

const LOCKED: AchievementState = AchievementState::Locked(None);
const ELSEWHERE: AchievementState = AchievementState::Unlocked(None);

fn unlocked_at(seconds: u64) -> AchievementState {
    AchievementState::Unlocked(Some(at(seconds)))
}

#[test]
fn a_session_counts_the_achievements_unlocked_in_it() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    assert!(console.store(&ada, "ada", "da", &[1, 2, 3], &[])?);
    let minutes = Duration::from_secs(10 * 60);
    let play = |ended| {
        console
            .library
            .record_session(&ada, &id_of("a"), at(ended), minutes)
    };
    console.unlock(&ada, "ada", "da", &[(1, 1_500)])?;
    play(2_000)?;
    console.unlock(&ada, "ada", "da", &[(2, 2_500)])?;
    play(3_000)?;
    play(10_000)?;

    let counted = |count| {
        console.rows(&format!(
            "activity_sessions WHERE json_extract(details, '$.achievements') IS {count}"
        ))
    };
    assert_eq!((counted("2")?, counted("NULL")?), (1, 1));
    Ok(())
}

#[test]
fn a_session_finishes_a_game_when_its_unlocks_first_beat_it() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    // 1 and 2 make its progression, 3 and 4 are winning conditions; 1 was unlocked elsewhere.
    let mut game = list("da", &[1, 2, 3, 4], &[1]);
    for achievement in &mut game.achievements {
        achievement.toward = Some(match achievement.id {
            1 | 2 => Toward::Progression,
            _ => Toward::Win,
        });
    }
    assert!(
        console
            .library
            .store_achievements(&ada, "ada", &game, at(1_000))?
    );
    let finished = || console.rows("activity_sessions WHERE details LIKE '%finished%'");
    let play = |ended| {
        console
            .library
            .record_session(&ada, &id_of("a"), at(ended), Duration::from_secs(600))
    };

    console.unlock(&ada, "ada", "da", &[(3, 1_900)])?;
    play(2_000)?;
    assert_eq!(finished()?, 0);
    console.unlock(&ada, "ada", "da", &[(2, 9_900)])?;
    play(10_000)?;
    assert_eq!(finished()?, 1);
    console.unlock(&ada, "ada", "da", &[(4, 19_900)])?;
    play(20_000)?;
    assert_eq!(finished()?, 1);
    Ok(())
}

#[test]
fn an_unlock_is_recorded_once_and_sent_in_the_order_of_the_play() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    assert!(console.store(&ada, "ada", "da", &[30, u32::MAX, 20, 10], &[10])?);
    assert_eq!(console.watched(&ada, "a")?, [30, u32::MAX, 20]);

    assert_eq!(
        console.unlock(&ada, "ada", "da", &[(u32::MAX, 2_000)])?,
        [u32::MAX]
    );
    // The clock was set back, and a shell that restarts is told everything again.
    assert_eq!(
        console.unlock(
            &ada,
            "ada",
            "da",
            &[(u32::MAX, 9_000), (20, 500), (10, 600)]
        )?,
        [20]
    );
    let states = [
        (30, LOCKED),
        (u32::MAX, unlocked_at(2_000)),
        (20, unlocked_at(500)),
        (10, ELSEWHERE),
    ];
    assert_eq!(console.states(&ada, "a")?, states);
    assert_eq!(console.watched(&ada, "a")?, [30]);
    assert_eq!(
        console.library.unlocks_to_send(&ada)?,
        [(u32::MAX, 2_000), (20, 500)].map(|(achievement, at)| Unlock {
            achievement,
            game: "da".to_owned(),
            at,
        })
    );

    console.library.unlock_sent(&ada, "ada", u32::MAX)?;
    assert_eq!(console.waiting(&ada)?, [20]);
    // The service has it although its answer was cut.
    assert!(console.store(&ada, "ada", "da", &[30, u32::MAX, 20, 10], &[20])?);
    assert!(console.waiting(&ada)?.is_empty());
    assert_eq!(console.states(&ada, "a")?, states);

    console.unlock(&ada, "ada", "da", &[(30, 3_000)])?;
    assert_eq!(
        console.library.achievements_to_watch(&ada, &id_of("a"))?,
        None
    );
    Ok(())
}

#[test]
fn signing_out_keeps_the_unlocks_for_the_same_account() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    console.unlock(&ada, "ada", "da", &[(1, 2_000)])?;

    assert!(console.library.sign_out_achievements(&ada)?);
    assert!(!console.library.sign_out_achievements(&ada)?);
    assert_eq!(console.library.achievement_account(&ada)?, None);
    assert!(console.states(&ada, "a")?.is_empty());
    assert!(console.waiting(&ada)?.is_empty());
    assert!(console.to_fetch(&ada, 1_000)?.is_empty());
    assert_eq!(console.rows("achievement_conditions")?, 0);
    // The game goes on with what it was started with.
    assert!(console.unlock(&ada, "ada", "da", &[(2, 2_500)])?.is_empty());

    console
        .library
        .sign_in_achievements(&ada, &signed_in("ada"))?;
    assert_eq!(console.waiting(&ada)?, [1, 2]);
    assert_eq!(console.to_fetch(&ada, 1_000)?.len(), 3);
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    assert_eq!(
        console.states(&ada, "a")?,
        [(1, unlocked_at(2_000)), (2, unlocked_at(2_500))]
    );
    Ok(())
}

#[test]
fn an_unlock_outlives_the_list_that_the_game_was_started_with() -> TestResult {
    let console = Console::new()?;
    let (ada, alan) = (console.player("ada")?, console.player("alan")?);
    console.store(&ada, "ada", "da", &[1, 2, 3], &[])?;
    let (session, _) = console
        .library
        .achievements_to_watch(&ada, &id_of("a"))?
        .ok_or("nothing to watch")?;
    assert_eq!(session, self::session("ada", "da"));

    console.store(&alan, "alan", "da", &[2, 3], &[])?;
    let library = &console.library;
    assert!(
        library
            .record_unlocks(&ada, &session, &[(1, 2_000)])?
            .is_empty(),
        "nothing is left to say of it"
    );
    library.set_achievement_digest(&id_of("a"), None)?;
    let new = library.record_unlocks(&ada, &session, &[(1, 2_000), (2, 2_100)])?;
    assert_eq!(new.len(), 1);
    assert_eq!(
        (new[0].id.as_str(), new[0].state),
        ("2", unlocked_at(2_100))
    );
    assert_eq!(console.waiting(&ada)?, [1, 2]);
    assert!(console.waiting(&alan)?.is_empty());
    Ok(())
}

#[test]
fn a_game_is_not_watched_while_achievements_are_off() -> TestResult {
    let console = Console::new()?;
    let shows = || -> Result<Vec<bool>, Error> {
        let profiles = console.library.profiles()?;
        Ok(profiles
            .iter()
            .map(|player| player.shows_achievements)
            .collect())
    };
    let ada = console.library.create_profile("cat")?.id;
    let bob = console.player("bob")?;
    assert_eq!(shows()?, [false, true]);
    console.store(&bob, "bob", "da", &[1, 2], &[2])?;
    assert_eq!(console.watched(&bob, "a")?, [1]);

    assert!(console.library.show_achievements(&bob, false)?);
    assert_eq!(shows()?, [false, false]);
    assert!(console.watched(&bob, "a")?.is_empty());
    // By a game that was open when they were turned off.
    let session = session("bob", "da");
    assert!(console.unlock(&bob, "bob", "da", &[(1, 2_000)])?.is_empty());
    let progress = [(1, 5, 10)];
    (console.library).record_achievement_progress(&bob, &session, &progress)?;
    assert!(console.waiting(&bob)?.is_empty());
    assert_eq!(console.states(&bob, "a")?[0], (1, LOCKED));
    assert!(console.library.show_achievements(&bob, true)?);
    assert_eq!(console.watched(&bob, "a")?, [1]);

    assert!(console.library.remove_profile(&ada)?);
    assert!(!console.library.show_achievements(&ada, true)?);
    Ok(())
}

#[test]
fn an_unlock_is_told_to_the_account_that_made_it_only() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1], &[])?;
    console
        .library
        .sign_in_achievements(&ada, &signed_in("lovelace"))?;
    console.store(&ada, "lovelace", "da", &[1], &[])?;
    assert!(console.unlock(&ada, "ada", "da", &[(1, 2_000)])?.is_empty());
    assert_eq!(console.states(&ada, "a")?, [(1, LOCKED)]);
    Ok(())
}

#[test]
fn an_unlock_is_told_for_its_source_only() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1], &[])?;
    let game = id_of("a");
    let console = console.reopen_after(&format!(
        "INSERT INTO achievement_accounts VALUES ('{ada}', 'steam', 'ada', 'Ada', NULL);
         INSERT INTO achievement_games VALUES ('{game}', 'steam', '440');
         INSERT INTO achievement_lists VALUES ('{ada}', 'steam', '440', 1);
         INSERT INTO achievements VALUES ('steam', '440', '1', 0, 'Title', '', NULL);"
    ))?;
    assert_eq!(console.unlock(&ada, "ada", "da", &[(1, 2_000)])?, [1]);
    let achievements = console.library.achievements(&ada, &game)?;
    let states: Vec<_> = achievements
        .iter()
        .map(|achievement| (achievement.source.as_str(), achievement.state))
        .collect();
    assert_eq!(
        states,
        [("retroachievements", unlocked_at(2_000)), ("steam", LOCKED)]
    );
    Ok(())
}

#[test]
fn the_conditions_stay_while_a_profile_is_signed_in() -> TestResult {
    let console = Console::new()?;
    let (ada, alan) = (console.player("ada")?, console.player("alan")?);
    console.store(&ada, "ada", "da", &[1], &[])?;
    console.library.sign_out_achievements(&alan)?;
    assert_eq!(console.watched(&ada, "a")?, [1]);
    assert!(console.library.remove_profile(&ada)?);
    assert_eq!(console.rows("achievement_conditions")?, 0);
    Ok(())
}

#[test]
fn another_account_starts_from_its_own_unlocks() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    console.unlock(&ada, "ada", "da", &[(1, 2_000)])?;
    let progress = [(2, 3, 10)];
    console
        .library
        .record_achievement_progress(&ada, &session("ada", "da"), &progress)?;

    console
        .library
        .sign_in_achievements(&ada, &signed_in("lovelace"))?;
    assert!(
        console.states(&ada, "a")?.is_empty(),
        "what this account unlocked is not known yet"
    );
    assert!(console.waiting(&ada)?.is_empty());
    assert!(
        !console.store(&ada, "ada", "da", &[1], &[1])?,
        "the answer to a conversation of the last account"
    );
    console.store(&ada, "lovelace", "da", &[1, 2], &[2])?;
    assert_eq!(console.states(&ada, "a")?, [(1, LOCKED), (2, ELSEWHERE)]);

    console
        .library
        .sign_in_achievements(&ada, &signed_in("ada"))?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    let half = AchievementState::Locked(Some(AchievementProgress {
        value: 3,
        target: 10,
    }));
    assert_eq!(
        console.states(&ada, "a")?,
        [(1, unlocked_at(2_000)), (2, half)]
    );
    assert_eq!(console.waiting(&ada)?, [1]);
    Ok(())
}

#[test]
fn two_profiles_with_one_account_have_their_own_unlocks() -> TestResult {
    let console = Console::new()?;
    let (ada, alan) = (console.player("shared")?, console.player("shared")?);
    console.store(&ada, "shared", "da", &[1, 2], &[])?;
    assert_eq!(console.to_fetch(&alan, 1_000)?.len(), 3);
    console.store(&alan, "shared", "da", &[1, 2], &[])?;
    console.unlock(&ada, "shared", "da", &[(1, 2_000)])?;
    assert_eq!(console.states(&alan, "a")?, [(1, LOCKED), (2, LOCKED)]);
    assert!(console.waiting(&alan)?.is_empty());

    console.library.unlock_sent(&ada, "shared", 1)?;
    console.store(&alan, "shared", "da", &[1, 2], &[1])?;
    assert_eq!(console.states(&alan, "a")?, [(1, ELSEWHERE), (2, LOCKED)]);

    assert!(console.library.remove_profile(&alan)?);
    assert_eq!(
        console.states(&ada, "a")?,
        [(1, unlocked_at(2_000)), (2, LOCKED)]
    );
    for (table, left) in [
        ("achievement_accounts", 1),
        ("achievement_lists", 1),
        ("achievement_unlocks", 1),
        ("achievement_conditions", 1),
    ] {
        assert_eq!(console.rows(table)?, left, "{table}");
    }
    Ok(())
}

#[test]
fn a_refused_token_leaves_the_achievements_and_asks_to_sign_in() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    let account = console
        .library
        .achievement_account(&ada)?
        .ok_or("no account")?;
    assert_eq!(account.name, "ada the Player");
    assert!(!format!("{account:?}").contains("secret"));
    let access = account.access.ok_or("no token")?;

    assert!(console.library.refuse_achievement_access(&ada, &access)?);
    let account = console
        .library
        .achievement_account(&ada)?
        .ok_or("no account")?;
    assert_eq!((account.user.as_str(), account.access), ("ada", None));
    assert_eq!(console.unlock(&ada, "ada", "da", &[(1, 2_000)])?, [1]);
    assert_eq!(console.watched(&ada, "a")?, [2]);

    let again = SignedIn {
        token: "another".to_owned(),
        ..signed_in("ada")
    };
    console.library.sign_in_achievements(&ada, &again)?;
    assert!(
        !console.library.refuse_achievement_access(&ada, &access)?,
        "the refusal of the last token comes late"
    );
    assert_eq!(console.watched(&ada, "a")?, [2]);
    assert_eq!(console.waiting(&ada)?, [1]);
    assert_eq!(console.to_fetch(&ada, 1_000)?.len(), 3);
    Ok(())
}

#[test]
fn a_list_that_changes_keeps_the_unlocks() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    console.unlock(&ada, "ada", "da", &[(1, 2_000), (2, 2_100)])?;
    assert!(console.watched(&ada, "a")?.is_empty());

    console.store(&ada, "ada", "da", &[3, 2], &[])?;
    assert_eq!(
        console.states(&ada, "a")?,
        [(3, LOCKED), (2, unlocked_at(2_100))]
    );
    assert_eq!(console.watched(&ada, "a")?, [3]);
    assert_eq!(console.waiting(&ada)?, [1, 2]);
    let counts = console.library.achievement_counts(&ada)?;
    assert_eq!(counts, [(id_of("a"), count(1, 2))]);

    console.store(&ada, "ada", "da", &[], &[])?;
    assert!(console.states(&ada, "a")?.is_empty());
    console.store(&ada, "ada", "da", &[1], &[])?;
    assert_eq!(console.states(&ada, "a")?, [(1, unlocked_at(2_000))]);
    Ok(())
}

#[test]
fn a_game_added_back_has_its_achievements_once_identified() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    console.store(&ada, "ada", "db", &[3], &[])?;
    console.unlock(&ada, "ada", "da", &[(1, 2_000)])?;

    for game in ["a", "b"] {
        assert!(console.library.remove(&id_of(game), |_| {})?);
    }
    assert_eq!(console.to_fetch(&ada, 1_000)?, ["dc"]);
    assert_eq!(console.waiting(&ada)?, [1]);
    assert!(console.library.achievement_counts(&ada)?.is_empty());
    assert_eq!(
        console.library.profile_achievement_count(&ada)?,
        count(1, 2),
        "what was done in a removed game still counts"
    );

    console.import(&["a"])?;
    let unidentified = console.library.games_without_achievement_digest()?;
    assert_eq!(
        unidentified.iter().map(|game| game.id).collect::<Vec<_>>(),
        [id_of("a")]
    );
    console.identify("a", "da")?;
    assert_eq!(
        console.states(&ada, "a")?,
        [(1, unlocked_at(2_000)), (2, LOCKED)]
    );
    assert_eq!(console.watched(&ada, "a")?, [2]);
    Ok(())
}

#[test]
fn a_digest_is_computed_once_even_when_there_is_none() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    let library = &console.library;
    assert!(library.games_without_achievement_digest()?.is_empty());
    assert_eq!(
        library.achievement_digest(&id_of("a"))?.as_deref(),
        Some("da")
    );
    assert!(library.set_achievement_digest(&id_of("a"), None)?);
    assert_eq!(library.achievement_digest(&id_of("a"))?, None);
    assert!(library.games_without_achievement_digest()?.is_empty());
    assert_eq!(console.to_fetch(&ada, 1_000)?.len(), 2);

    assert!(!library.set_achievement_digest(&id_of("unknown"), Some("d"))?);
    for digest in ["", "d a", "../d", &"d".repeat(65)] {
        assert!(matches!(
            library.set_achievement_digest(&id_of("a"), Some(digest)),
            Err(Error::InvalidDigest)
        ));
    }
    Ok(())
}

#[test]
fn lists_are_fetched_when_missing_then_when_played_and_old_the_last_played_first() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    let now = 100 * DAY.as_secs();
    // Later than the import, which is today, and than `now`.
    let played = SystemTime::now() + DAY;
    for (game, later) in [("b", 2), ("c", 1)] {
        console.library.record_session(
            &ada,
            &id_of(game),
            played + Duration::from_secs(later),
            DAY,
        )?;
    }
    assert_eq!(console.to_fetch(&ada, now)?, ["db", "dc", "da"]);

    let store = |digest, seconds| {
        console
            .library
            .store_achievements(&ada, "ada", &list(digest, &[], &[]), at(seconds))
    };
    assert!(store("db", now - DAY.as_secs() - 1)?);
    assert!(store("dc", now - DAY.as_secs())?);
    assert_eq!(console.to_fetch(&ada, now)?, ["da", "db"]);
    assert_eq!(
        console
            .library
            .achievement_lists_to_fetch(&ada, at(now), Duration::MAX)?,
        ["da"]
    );
    // Never played since.
    assert!(store("da", now - 2 * DAY.as_secs())?);
    assert_eq!(console.to_fetch(&ada, now)?, ["db"]);
    // The clock was ahead when the list was fetched.
    assert!(store("da", now + 1)?);
    assert!(store("db", now)?);
    assert_eq!(console.to_fetch(&ada, now)?, ["da"]);
    assert!(!store("unknown", now)?);
    Ok(())
}

#[test]
fn games_with_one_digest_share_their_list_and_count_once() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.identify("b", "da")?;
    assert_eq!(console.to_fetch(&ada, 1_000)?.len(), 2);
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    // The list of another version of the game, with an achievement of the first.
    console.store(&ada, "ada", "dc", &[2, 3], &[])?;
    console.unlock(&ada, "ada", "da", &[(2, 2_000)])?;
    assert_eq!(
        console.states(&ada, "c")?,
        [(2, unlocked_at(2_000)), (3, LOCKED)]
    );
    let counts = console.library.achievement_counts(&ada)?;
    assert_eq!(counts.len(), 3);
    assert!(counts.iter().all(|(_, counted)| *counted == count(1, 2)));
    assert_eq!(
        console.library.profile_achievement_count(&ada)?,
        count(1, 3)
    );
    Ok(())
}

#[test]
fn the_latest_unlocks_come_first_and_leave_room_for_each_game() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2, 3], &[])?;
    console.store(&ada, "ada", "db", &[4, 5], &[])?;
    console.unlock(
        &ada,
        "ada",
        "da",
        &[(1, 2_000), (2, 4_000), (3, 5_000), (4, 3_000)],
    )?;
    let ids = |of_each| -> Result<Vec<_>, Error> {
        let latest = console.library.latest_unlocks(&ada, of_each)?;
        let ids = latest.into_iter().map(|(_, achievement)| achievement.id);
        Ok(ids.collect())
    };
    assert_eq!(ids(2)?, ["3", "2", "4"]);
    assert_eq!(ids(3)?, ["3", "2", "4", "1"]);
    assert!(console.library.sign_out_achievements(&ada)?);
    assert!(ids(3)?.is_empty());
    Ok(())
}

/// Another source has its own account, its own key for a game and texts for its ids, one of
/// which reads as an id of the first source.
#[test]
fn the_games_of_every_source_are_read_together() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[1])?;
    let game = id_of("b");
    let console = console.reopen_after(&format!(
        "INSERT INTO achievement_accounts VALUES ('{ada}', 'steam', '7656', 'Ada', NULL);
         INSERT INTO achievement_games VALUES ('{game}', 'steam', '480');
         INSERT INTO achievement_lists VALUES ('{ada}', 'steam', '480', 1000);
         INSERT INTO achievements VALUES ('steam', '480', '2', 0, 'First', '', NULL),
             ('steam', '480', '480/ACH_WIN', 1, 'Second', '', NULL);
         INSERT INTO achievement_unlocks
             VALUES ('{ada}', 'steam', '7656', '480/ACH_WIN', '480', 2000, 0);"
    ))?;
    let shown = console.library.achievements(&ada, &game)?;
    let shown: Vec<_> = (shown.iter())
        .map(|achievement| (achievement.id.as_str(), achievement.state))
        .collect();
    assert_eq!(shown, [("2", LOCKED), ("480/ACH_WIN", unlocked_at(2_000))]);
    assert_eq!(console.states(&ada, "a")?, [(1, ELSEWHERE), (2, LOCKED)]);
    let counts = console.library.achievement_counts(&ada)?;
    assert!(counts.contains(&(game, count(1, 2))));
    assert_eq!(
        console.library.profile_achievement_count(&ada)?,
        count(2, 4)
    );
    let latest = console.library.latest_unlocks(&ada, 1)?;
    let latest: Vec<_> = (latest.iter())
        .map(|(game, achievement)| (*game, achievement.id.as_str(), achievement.state))
        .collect();
    assert_eq!(
        latest,
        [
            (game, "480/ACH_WIN", unlocked_at(2_000)),
            (id_of("a"), "1", ELSEWHERE)
        ]
    );

    assert!(console.library.sign_out_achievements(&ada)?);
    assert_eq!(
        console.library.profile_achievement_count(&ada)?,
        count(1, 2)
    );
    Ok(())
}

#[test]
fn progress_is_that_of_the_last_pause_that_told_it() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    let progress =
        |value, target| AchievementState::Locked(Some(AchievementProgress { value, target }));
    for (told, first, second) in [
        (
            vec![(1, 5, 10), (2, u32::MAX, 7)],
            progress(5, 10),
            progress(7, 7),
        ),
        (
            vec![(1, 4, 10), (404, 1, 2)],
            progress(4, 10),
            progress(7, 7),
        ),
        (vec![], progress(4, 10), progress(7, 7)),
    ] {
        console
            .library
            .record_achievement_progress(&ada, &session("ada", "da"), &told)?;
        assert_eq!(console.states(&ada, "a")?, [(1, first), (2, second)]);
    }
    console.unlock(&ada, "ada", "da", &[(1, 2_000)])?;
    assert_eq!(console.states(&ada, "a")?[0], (1, unlocked_at(2_000)));
    Ok(())
}

#[test]
fn what_the_service_says_is_bounded_and_cleaned() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    let mut answer = list("da", &(0..3_000).collect::<Vec<_>>(), &[5, 5, 999_999]);
    answer.achievements[1].title = format!("Two\nlines\u{202e}{}", "x".repeat(1_000));
    answer.achievements[1].description = "é".repeat(5_000);
    answer.achievements[1].condition = "1".repeat(100_000);
    answer.achievements[1].picture = "../../settings".to_owned();
    answer.achievements[2].id = 1;
    console
        .library
        .store_achievements(&ada, "ada", &answer, at(1_000))?;

    let shown = console.library.achievements(&ada, &id_of("a"))?;
    assert_eq!(shown.len(), 1_998, "without the ids 0 and 2");
    assert!(shown[0].title.starts_with("Two linesxxx"));
    assert_eq!(shown[0].title.chars().count(), 200);
    assert_eq!(shown[0].description.chars().count(), 500);
    assert_eq!((shown[0].id.as_str(), shown[0].position), ("1", 1));
    assert_eq!(shown[0].picture, None);
    assert_eq!(console.watched(&ada, "a")?[0], 3);
    assert_eq!(console.rows("achievement_unlocks")?, 1);

    for (user, token) in [("", "t"), ("a\nb", "t"), ("a", ""), ("a", "t\0")] {
        let account = SignedIn {
            user: user.to_owned(),
            name: String::new(),
            token: token.to_owned(),
        };
        assert!(matches!(
            console.library.sign_in_achievements(&ada, &account),
            Err(Error::InvalidAccount)
        ));
    }
    let nameless = SignedIn {
        name: "\n".to_owned(),
        ..signed_in("ada")
    };
    console.library.sign_in_achievements(&ada, &nameless)?;
    let account = console.library.achievement_account(&ada)?;
    assert_eq!(account.ok_or("no account")?.name, "ada");
    Ok(())
}

#[test]
fn the_conditions_of_a_list_are_bounded_together() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    let mut answer = list("da", &(1..=100).collect::<Vec<_>>(), &[]);
    for achievement in &mut answer.achievements {
        achievement.condition = "1".repeat(60_000);
    }
    console
        .library
        .store_achievements(&ada, "ada", &answer, at(1_000))?;
    assert_eq!(console.states(&ada, "a")?.len(), 100);
    assert_eq!(console.watched(&ada, "a")?.len(), 69);
    Ok(())
}

#[test]
fn a_profile_that_lost_its_row_is_found_by_its_unlocks() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1], &[1])?;
    let console = console.reopen_after("DELETE FROM profiles")?;
    assert_eq!(console.states(&ada, "a")?, [(1, ELSEWHERE)]);
    Ok(())
}

#[test]
fn pictures_are_asked_for_once_they_are_missing() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[2, 1, 3], &[])?;
    console.store(&ada, "ada", "db", &[1], &[])?;
    let pictures = console.dir.path().join("pictures");
    let mut missing = console
        .library
        .missing_achievement_pictures(&ada, &pictures)?;
    missing.sort();
    assert_eq!(missing, ["p1", "p2", "p3"]);
    fs::create_dir(&pictures)?;
    for name in ["p1.png", "p2.png.partial"] {
        fs::write(pictures.join(name), b"")?;
    }
    console.library.remove(&id_of("b"), |_| {})?;
    assert_eq!(
        console
            .library
            .missing_achievement_pictures(&ada, &pictures)?,
        ["p2", "p3"]
    );
    Ok(())
}

#[test]
fn a_profile_that_is_not_there_records_nothing() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1], &[])?;
    let unknown = ProfileId::generate();
    let library = &console.library;
    assert!(!library.sign_in_achievements(&unknown, &signed_in("ada"))?);
    assert!(!console.store(&unknown, "ada", "da", &[1], &[1])?);
    assert!(
        console
            .unlock(&unknown, "ada", "da", &[(1, 2_000)])?
            .is_empty()
    );
    library.record_achievement_progress(&unknown, &session("ada", "da"), &[(1, 1, 2)])?;
    assert_eq!(console.rows("achievement_unlocks")?, 0);
    assert_eq!(console.rows("achievement_progress")?, 0);
    Ok(())
}

#[test]
fn a_damaged_database_keeps_the_unlocks_and_fetches_the_lists_again() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    for digest in ["da", "db", "dc"] {
        console.store(&ada, "ada", digest, &[1, u32::MAX], &[])?;
    }
    console.unlock(&ada, "ada", "da", &[(u32::MAX, 2_000)])?;
    assert!(console.to_fetch(&ada, 1_000)?.is_empty());
    let console = console.reopen_after(
        "ALTER TABLE achievements ADD COLUMN damage TEXT;
         DELETE FROM achievements WHERE key = 'da' AND id = '1';",
    )?;
    let damaged = console.dir.path().join("library/library.sqlite.damaged-1");
    assert!(damaged.exists());
    assert_eq!(console.states(&ada, "a")?, [(u32::MAX, unlocked_at(2_000))]);
    assert_eq!(console.waiting(&ada)?, [u32::MAX]);
    assert_eq!(console.to_fetch(&ada, 1_000)?.len(), 3);
    let account = console.library.achievement_account(&ada)?;
    assert!(account.ok_or("no account")?.access.is_some());
    Ok(())
}

#[test]
fn a_damaged_value_costs_no_more_than_its_row() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2, 3], &[])?;
    console.unlock(&ada, "ada", "da", &[(1, 2_000), (2, 2_000)])?;
    let console = console.reopen_after(
        "UPDATE achievements SET title = CAST(x'ff' AS TEXT) WHERE id = '1';
         UPDATE achievements SET picture = '../p' WHERE id = '2';
         UPDATE achievements SET description = CAST(x'ff' AS TEXT) WHERE id = '3';
         UPDATE achievement_conditions SET conditions = x'00';
         UPDATE achievement_unlocks SET at = -5 WHERE achievement = '2';",
    )?;
    let shown = console.library.achievements(&ada, &id_of("a"))?;
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].id.as_str(), &shown[0].picture), ("2", &None));
    assert!(console.watched(&ada, "a")?.is_empty());
    assert_eq!(console.library.unlocks_to_send(&ada)?[1].at, 0);
    Ok(())
}

#[test]
fn a_profile_whose_id_changes_keeps_its_achievements() -> TestResult {
    let console = Console::new()?;
    let ada = console.player("ada")?;
    console.store(&ada, "ada", "da", &[1, 2], &[])?;
    console.unlock(&ada, "ada", "da", &[(1, 2_000)])?;
    let new = console.library.separate_profile(&ada)?.ok_or("no new id")?;
    assert!(console.library.achievement_account(&ada)?.is_none());
    assert!(console.library.achievement_account(&new)?.is_some());
    assert_eq!(
        console.states(&new, "a")?,
        [(1, unlocked_at(2_000)), (2, LOCKED)]
    );
    assert_eq!(console.waiting(&new)?, [1]);
    assert_eq!(console.watched(&new, "a")?, [2]);
    Ok(())
}

/// A library of 2,000 games, one with 200 achievements and the others with 50. The bounds are
/// far above what it takes, and far below what a query that reads every list for each game
/// would.
#[test]
fn a_large_library_stays_fast() -> TestResult {
    const GAMES: u32 = 2_000;
    let console = Console::new()?;
    let ada = console.player("ada")?;
    let games: Vec<_> = (0..GAMES).map(|n| format!("game {n}")).collect();
    // On a drive that is away, since their files do not exist.
    let mut sql = "BEGIN; INSERT INTO drives VALUES ('serial-1', 'Drive', 1);".to_owned();
    for (n, game) in games.iter().enumerate() {
        let id = id_of(game);
        sql.push_str(&format!(
            "INSERT INTO games (id, system, title, extension, size, added, is_setup, installed)
                 VALUES ('{id}', 'gba', '{game}', 'gba', 1, {n}, 0, 0);
             INSERT INTO drive_games VALUES ('{id}', 'serial-1');
             INSERT INTO achievement_games VALUES ('{id}', 'retroachievements', 'digest{n}');"
        ));
    }
    let console = console.reopen_after(&(sql + "COMMIT;"))?;
    let first = |n: u32| 1 + n * 200;
    for n in 0..GAMES {
        let size = if n == 0 { 200 } else { 50 };
        let ids: Vec<_> = (first(n)..first(n) + size).collect();
        assert!(console.store(&ada, "ada", &format!("digest{n}"), &ids, &ids[..5])?);
    }

    let started = Instant::now();
    assert_eq!(console.states(&ada, &games[0])?.len(), 200);
    assert_eq!(console.watched(&ada, &games[0])?.len(), 195);
    let unlocked: Vec<_> = (6..=200).map(|id| (id, 2_000)).collect();
    assert_eq!(
        console.unlock(&ada, "ada", "digest0", &unlocked)?.len(),
        195
    );
    let one_game = started.elapsed();
    assert!(one_game < Duration::from_secs(1), "{one_game:?}");

    let started = Instant::now();
    assert_eq!(console.to_fetch(&ada, 1_000)?.len(), 3);
    let counts = console.library.achievement_counts(&ada)?;
    assert_eq!(counts.len(), 2_000);
    assert!(counts.contains(&(id_of(&games[0]), count(200, 200))));
    assert_eq!(
        console.library.profile_achievement_count(&ada)?,
        count(10_195, 100_150)
    );
    assert_eq!(console.library.latest_unlocks(&ada, 5)?.len(), 10_000);
    let missing = console
        .library
        .missing_achievement_pictures(&ada, console.dir.path())?;
    assert_eq!(missing.iter().collect::<HashSet<_>>().len(), 100_150);
    let whole_library = started.elapsed();
    assert!(whole_library < Duration::from_secs(20), "{whole_library:?}");
    Ok(())
}
