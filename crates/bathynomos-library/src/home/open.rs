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
}

pub(super) struct OpenGames {
    directory: PathBuf,
    boot: String,
    games: BTreeMap<(ProfileId, GameId), OpenGame>,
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
        };
        Self {
            directory: directory.to_owned(),
            boot,
            games: games
                .map(|(profile, game, session)| ((profile, game), running(session)))
                .collect(),
        }
    }

    pub fn begin(&mut self, profile: &ProfileId, game: &GameId, session: SessionId) {
        let open = OpenGame {
            session,
            is_held: false,
        };
        self.games.insert((*profile, *game), open);
        self.write();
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
        open.is_held = is_held;
        Some(open.session)
    }

    pub fn is_open(&self, profile: &ProfileId, game: &GameId) -> bool {
        self.games.contains_key(&(*profile, *game))
    }

    /// Whether nothing of the save of a game can be read now.
    pub fn is_running(&self, profile: &ProfileId, game: &GameId) -> bool {
        let open = self.games.get(&(*profile, *game));
        open.is_some_and(|open| !open.is_held)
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
