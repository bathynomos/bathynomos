//! The checks of the units that deal with RetroAchievements. None has anything to send.

use std::fs;
use std::future;
use std::path::PathBuf;
use std::time::Duration;

use bathynomos_achievements::talk::{Account, End, Task};
use bathynomos_games::SystemId;

use super::{Outcome, Run, fail, within};

const PATIENCE: Duration = Duration::from_secs(10);

impl Run {
    pub(super) async fn retroachievements(&mut self) {
        let outcome = self.identified().await;
        self.record("identifying-a-game", outcome);
        let outcome = self.refused_a_player().await;
        self.record("talking-to-a-service", outcome);
        self.clean_up();
    }

    async fn identified(&self) -> Outcome {
        let directory = self.root.join("identified");
        fs::create_dir_all(&directory).map_err(fail)?;
        let game = directory.join("a game.gba");
        fs::write(&game, "abc").map_err(fail)?;
        let digest = "900150983cd24fb0d6963f7d28e17f72";
        let nothing: PathBuf = directory.join("nothing.iso");
        fs::write(&nothing, "abc").map_err(fail)?;
        for (system, content, seen, expected) in [
            (SystemId::Gba, &game, None, Some(digest)),
            (SystemId::Gba, &game, Some(&*directory), Some(digest)),
            (SystemId::Psp, &nothing, None, None),
            (SystemId::N3ds, &game, None, None),
        ] {
            let identify = self
                .games
                .identify(system, content, seen, future::pending());
            let found = within(PATIENCE, identify).await?.map_err(fail)?;
            if found.as_deref() != expected {
                return Err(format!("a game of {system} has the digest {found:?}"));
            }
            self.no_unit_left()?;
        }
        Ok(())
    }

    /// Talks for a player without a token, whom the program refuses by itself.
    async fn refused_a_player(&self) -> Outcome {
        let directory = self.root.join("pictures");
        fs::create_dir_all(&directory).map_err(fail)?;
        let task = Task {
            account: Account::Token {
                user: "player".to_owned(),
                token: String::new(),
            },
            unlocks: Vec::new(),
            games: vec!["0123".to_owned()],
            pictures: Vec::new(),
        };
        let mut answers = Vec::new();
        let talk = self.games.talk(
            &task,
            &directory,
            |answer| answers.push(answer),
            future::pending(),
        );
        let end = within(PATIENCE, talk).await?.map_err(fail)?;
        if end != End::Refused || !answers.is_empty() {
            return Err(format!(
                "the conversation ended with {end:?}, after {answers:?}"
            ));
        }
        self.no_unit_left()
    }
}
