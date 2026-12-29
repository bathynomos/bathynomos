//! The games that run, known again after the shell started again: a game goes on without it, and
//! nothing may take the place of its save meanwhile.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bathynomos_games::{GameId, ProfileId};
use bathynomos_save::SessionId;
use serde::{Deserialize, Serialize};
use tracing::error;

use super::choices::create_durably;
use super::kept::write_json;
use crate::whole::read_whole;

const OPEN_FILE: &str = "open.json";
const OPEN_LIMIT: u64 = 1024 * 1024;

/// Changes each time that the machine starts, when no game runs any more.
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";

#[derive(Serialize, Deserialize)]
struct Stored {
    boot: String,
    games: Vec<(ProfileId, GameId, SessionId)>,
}

struct OpenGame {
    session: SessionId,
    /// Whether what it saved is whole and stays as it is for now.
    is_held: bool,
    /// How many times it was no longer so.
    releases: u64,
}

/// Whether the save of a game can be read, the same for as long as the save stays as it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    /// The game does not run.
    Closed,
    /// The game is paused, after having gone on this many times.
    Held(u64),
    Running,
}

pub(super) struct OpenGames {
    directory: PathBuf,
    boot: String,
    games: BTreeMap<(ProfileId, GameId), OpenGame>,
    /// How many times each was started.
    begun: BTreeMap<(ProfileId, GameId), u64>,
}

impl OpenGames {
    /// Those that the file in `directory` names, if the machine did not start again since.
    pub fn read(directory: &Path) -> Self {
        let boot = fs::read_to_string(BOOT_ID).unwrap_or_else(|error| {
            error!(%error, "a start of the machine cannot be told from another");
            String::new()
        });
        let stored = read_whole(&directory.join(OPEN_FILE), OPEN_LIMIT)
            .and_then(|text| Ok(serde_json::from_slice::<Stored>(&text)?));
        let stored = match stored {
            Ok(stored) => Some(stored),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                error!(%error, "the games that a shell left open are not known");
                None
            }
        };
        let games = stored
            .filter(|stored| stored.boot == boot)
            .into_iter()
            .flat_map(|stored| stored.games);
        let running = |session| OpenGame {
            session,
            is_held: false,
            releases: 0,
        };
        Self {
            directory: directory.to_owned(),
            boot,
            games: games
                .map(|(profile, game, session)| ((profile, game), running(session)))
                .collect(),
            begun: BTreeMap::new(),
        }
    }

    pub fn begin(&mut self, profile: &ProfileId, game: &GameId, session: SessionId) {
        let open = OpenGame {
            session,
            is_held: false,
            releases: 0,
        };
        self.games.insert((*profile, *game), open);
        *self.begun.entry((*profile, *game)).or_default() += 1;
        self.write();
    }

    /// How many times a game was started, to know that it was not between two moments.
    pub fn begun(&self, profile: &ProfileId, game: &GameId) -> u64 {
        let begun = self.begun.get(&(*profile, *game));
        begun.copied().unwrap_or_default()
    }

    /// The run that it was.
    pub fn end(&mut self, profile: &ProfileId, game: &GameId) -> Option<SessionId> {
        let ended = self.games.remove(&(*profile, *game))?;
        self.write();
        Some(ended.session)
    }

    /// Says whether a game is paused with all that it saved written, and returns its run.
    pub fn hold(&mut self, profile: &ProfileId, game: &GameId, is_held: bool) -> Option<SessionId> {
        let open = self.games.get_mut(&(*profile, *game))?;
        open.releases += u64::from(open.is_held && !is_held);
        open.is_held = is_held;
        Some(open.session)
    }

    pub fn is_open(&self, profile: &ProfileId, game: &GameId) -> bool {
        self.games.contains_key(&(*profile, *game))
    }

    pub fn access(&self, profile: &ProfileId, game: &GameId) -> Access {
        match self.games.get(&(*profile, *game)) {
            None => Access::Closed,
            Some(open) if open.is_held => Access::Held(open.releases),
            Some(_) => Access::Running,
        }
    }

    pub fn all(&self) -> Vec<(ProfileId, GameId)> {
        self.games.keys().copied().collect()
    }

    fn write(&self) {
        let games = self.games.iter();
        let stored = Stored {
            boot: self.boot.clone(),
            games: games
                .map(|((profile, game), open)| (*profile, *game, open.session))
                .collect(),
        };
        let written = create_durably(&self.directory)
            .and_then(|()| write_json(&self.directory, OPEN_FILE, &stored));
        if let Err(error) = written {
            error!(%error, "a shell that starts again will not know which games run");
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn a_save_is_read_only_while_its_game_is_closed_or_stays_paused() -> io::Result<()> {
        let directory = tempdir()?;
        let (player, game) = (ProfileId::generate(), GameId::of_recipe("game"));
        let mut open = OpenGames::read(directory.path());
        assert!(open.access(&player, &game) == Access::Closed);
        open.begin(&player, &game, SessionId::generate()?);
        assert!(open.access(&player, &game) == Access::Running);
        open.hold(&player, &game, true);
        let paused = open.access(&player, &game);
        open.hold(&player, &game, true);
        assert!(open.access(&player, &game) == paused);
        open.hold(&player, &game, false);
        assert!(open.access(&player, &game) == Access::Running);
        // It may have saved between the two pauses.
        open.hold(&player, &game, true);
        assert!(open.access(&player, &game) != paused);
        Ok(())
    }

    #[test]
    fn the_start_of_a_game_is_not_that_of_another() -> io::Result<()> {
        let directory = tempdir()?;
        let player = ProfileId::generate();
        let (game, other) = (GameId::of_recipe("game"), GameId::of_recipe("other"));
        let mut open = OpenGames::read(directory.path());
        open.begin(&player, &other, SessionId::generate()?);
        assert_eq!(open.begun(&player, &game), 0);
        // A run is still known once it ended.
        open.begin(&player, &game, SessionId::generate()?);
        open.end(&player, &game);
        assert_eq!(open.begun(&player, &game), 1);
        Ok(())
    }

    #[test]
    fn a_game_left_open_is_known_after_the_shell_started_again() -> io::Result<()> {
        let directory = tempdir()?;
        let (player, game) = (ProfileId::generate(), GameId::of_recipe("game"));
        OpenGames::read(directory.path()).begin(&player, &game, SessionId::generate()?);
        let mut open = OpenGames::read(directory.path());
        assert!(open.access(&player, &game) == Access::Running);
        open.end(&player, &game);
        assert!(!OpenGames::read(directory.path()).is_open(&player, &game));
        Ok(())
    }
}
