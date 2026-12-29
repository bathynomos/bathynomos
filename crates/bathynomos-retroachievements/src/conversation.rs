//! One conversation with the service.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use bathynomos_achievements::talk::{Account, Achievement, Answer, End, Game, SignedIn, Task};
use bathynomos_rcheevos::service::{self, Player, Request, Service};
use serde::Deserialize;
use tracing::warn;

use crate::curl::{Curl, Reply};

/// The most that the service takes of the age of an unlock, in seconds: 14 days.
const OLDEST: u64 = 14 * 24 * 60 * 60;

/// Longest answer, in bytes. The largest lists have a few hundred thousand.
const ANSWER_LIMIT: u64 = 16 << 20;

/// Largest picture, in bytes. They have 64 pixels on a side.
const PICTURE_LIMIT: u64 = 1 << 20;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

pub(crate) struct Conversation<'a> {
    pub service: Service,
    pub curl: Curl,
    /// Where pictures go.
    pub directory: &'a Path,
}

/// Why something was not given.
enum Failure {
    /// The service has nothing to give for this, now or later.
    Nothing,
    End(End),
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

type Result<T> = std::result::Result<T, Failure>;

impl Conversation<'_> {
    /// Does `task`, and calls `tell` with each answer, an [`End`] last. An error is one of the
    /// console.
    pub(crate) fn hold(
        &self,
        task: &Task,
        mut tell: impl FnMut(Answer) -> io::Result<()>,
    ) -> io::Result<()> {
        let end = match self.go_through(task, &mut tell) {
            Ok(()) => End::Done,
            Err(Failure::Nothing) => End::Unreachable,
            Err(Failure::End(end)) => end,
            Err(Failure::Io(error)) => return Err(error),
        };
        tell(Answer::End(end))
    }

    fn go_through(
        &self,
        task: &Task,
        tell: &mut impl FnMut(Answer) -> io::Result<()>,
    ) -> Result<()> {
        let player = match &task.account {
            Account::Password { user, password } => {
                let account = self.sign_in(user, password)?;
                let player = Player::new(&account.user, &account.token);
                tell(Answer::SignedIn(account))?;
                player
            }
            Account::Token { user, token } => Player::new(user, token),
        }
        .ok_or(Failure::End(End::Refused))?;
        for unlock in &task.unlocks {
            let accepted = self.send(&player, unlock.achievement, &unlock.game, unlock.at)?;
            tell(Answer::Sent {
                achievement: unlock.achievement,
                accepted,
            })?;
        }
        for digest in &task.games {
            tell(Answer::Game(self.game(&player, digest)?))?;
        }
        for name in &task.pictures {
            match self.picture(name) {
                Ok(()) => tell(Answer::Picture(name.clone()))?,
                Err(Failure::Nothing) => warn!(name, "the service has no such picture"),
                Err(failure) => return Err(failure),
            }
        }
        Ok(())
    }

    fn sign_in(&self, user: &str, password: &str) -> Result<SignedIn> {
        let request = self
            .service
            .log_in(user, password)
            .ok_or(Failure::End(End::Refused))?;
        let login = service::read_login(&self.ask(Some(request))?).ok_or(Failure::Nothing)?;
        Ok(SignedIn {
            user: login.user,
            name: login.name,
            token: login.token,
        })
    }

    /// Whether the service took an unlock made `at` this time in the game `digest`.
    fn send(&self, player: &Player, achievement: u32, digest: &str, at: u64) -> Result<bool> {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |now| now.as_secs());
        let age = now.saturating_sub(at).min(OLDEST) as u32;
        let request = self.service.unlock(player, achievement, digest, age);
        match self.ask(request) {
            Ok(body) => service::read_unlock(&body).ok_or(Failure::End(End::Unreachable)),
            Err(Failure::Nothing) => Ok(false),
            Err(failure) => Err(failure),
        }
    }

    fn game(&self, player: &Player, digest: &str) -> Result<Game> {
        let mut game = Game {
            digest: digest.to_owned(),
            achievements: Vec::new(),
            unlocked: Vec::new(),
        };
        let body = match self.ask(self.service.sets(player, digest)) {
            Ok(body) => body,
            Err(Failure::Nothing) => return Ok(game),
            Err(failure) => return Err(failure),
        };
        let sets = service::read_sets(&body).ok_or(Failure::End(End::Unreachable))?;
        let mut asked = HashSet::new();
        for set in sets {
            if set.achievements.is_empty() {
                continue;
            }
            if asked.insert(set.game) {
                let body = self.ask(self.service.unlocks(player, set.game))?;
                let unlocked = service::read_unlocks(&body);
                game.unlocked
                    .extend(unlocked.ok_or(Failure::End(End::Unreachable))?);
            }
            game.achievements
                .extend(set.achievements.into_iter().map(|achievement| Achievement {
                    id: achievement.id,
                    title: achievement.title,
                    description: achievement.description,
                    condition: achievement.condition,
                    picture: achievement.picture,
                }));
        }
        Ok(game)
    }

    /// Writes a picture in the directory, whole or not at all.
    fn picture(&self, name: &str) -> Result<()> {
        let request = self.service.picture(name).ok_or(Failure::Nothing)?;
        let reply = self.reply(&request, PICTURE_LIMIT)?;
        match reply.status {
            200 if reply.body.starts_with(PNG) => {}
            200 | 403 | 404 | 410 => return Err(Failure::Nothing),
            _ => return Err(refusal(&reply)),
        }
        let partial = self.directory.join(format!("{name}.partial"));
        fs::write(&partial, &reply.body)?;
        fs::rename(partial, self.directory.join(format!("{name}.png")))?;
        Ok(())
    }

    /// What the service answers a request. One that could not be made asks for what cannot
    /// exist.
    fn ask(&self, request: Option<Request>) -> Result<Vec<u8>> {
        let reply = self.reply(&request.ok_or(Failure::Nothing)?, ANSWER_LIMIT)?;
        if reply.status == 200 {
            Ok(reply.body)
        } else {
            Err(refusal(&reply))
        }
    }

    fn reply(&self, request: &Request, limit: u64) -> Result<Reply> {
        self.curl
            .send(request, limit)?
            .ok_or(Failure::End(End::Unreachable))
    }
}

/// What an answer that is not a success means. The codes are those of the service's
/// `BaseApiAction`: without one, what answered is not the service, but what stands before it.
fn refusal(reply: &Reply) -> Failure {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Refusal {
        code: String,
    }
    let refusal: Option<Refusal> = serde_json::from_slice(&reply.body).ok();
    let code = refusal.as_ref().map(|refusal| refusal.code.as_str());
    warn!(status = reply.status, code, "the service refused a request");
    let end = match (reply.status, code) {
        (_, Some("invalid_credentials" | "expired_token")) => End::Refused,
        (_, Some("access_denied")) => End::Unconfirmed,
        (_, Some("unsupported_client")) => End::Outdated,
        (400..=428, Some(_)) => return Failure::Nothing,
        (403 | 408 | 429 | 500.., _) => End::Busy,
        _ => End::Unreachable,
    };
    Failure::End(end)
}

#[cfg(test)]
mod tests;
