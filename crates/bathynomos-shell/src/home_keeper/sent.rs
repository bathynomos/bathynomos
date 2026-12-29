//! The games that a player sends to another console. That one asks its own player before it
//! takes any, and then gets the game as it gets those that it asks for itself.
//!
//! The consoles tell each other so with a [`Word`], in the requests of the programs of the
//! consoles ([ADR 0093](../../../../docs/adr/0093-the-protocol-between-devices.md)).

use std::collections::BTreeSet;

use async_channel::Sender;
use bathynomos_games::{GameId, SystemId};
use bathynomos_library::sanitize_title;
use bathynomos_peer::{
    self as peer, DeviceKind, GameKey, ListedGame, PublicKey, Request, RequestError, Services,
};
use futures_util::FutureExt as _;
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use super::games::{key_of, version_id};
use super::{Answer, Keeper, device_id, key};
use crate::home_devices::{DeviceId, News, NotTaken, ProposedGame, Report, VersionId};

/// The name of the service that takes a [`Word`].
const SERVICE: &str = "send-game";

/// A word, and the device that says it.
pub(super) type Heard = (PublicKey, Word);

/// What a console tells another of a game that is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Word {
    /// The player sends this game.
    Sends(Box<ListedGame>),
    /// The player there is asked whether to take it.
    Asks(GameKey),
    Takes(GameKey),
    DoesNotTake(GameKey, Why),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Why {
    /// The player there said no.
    Declined,
    AlreadyHere,
    CannotRun,
    /// Something went wrong there.
    #[serde(other)]
    Failed,
}

/// Hands the words of the other consoles to the keeper.
pub(super) struct Mailbox(pub(super) Sender<Heard>);

impl Services for Mailbox {
    fn answer(&self, from: &PublicKey, service: &str, body: &str) -> Option<String> {
        if service != SERVICE {
            return None;
        }
        let word = serde_json::from_str(body)
            .inspect_err(|error| warn!(%from, %error, "a console sends a game in unknown words"))
            .ok()?;
        self.0.try_send((*from, word)).ok()?;
        Some(String::new())
    }
}

/// The games that go from a console to another once a player says so.
#[derive(Default)]
pub(super) struct Sent {
    /// Those of this console that another one was asked to take.
    out: BTreeSet<(PublicKey, GameKey)>,
    /// Those that the player of this console was not asked about yet, one for each device.
    proposed: Vec<Proposed>,
}

struct Proposed {
    from: PublicKey,
    game: ListedGame,
}

impl<R: Fn(Report)> Keeper<R> {
    pub(super) fn send_game(&mut self, game: GameId, to: DeviceId) {
        let device = key(to);
        let listed = self.library.game_to_send(&game).unwrap_or_else(|error| {
            error!(%game, %error, "cannot read a game to send");
            None
        });
        let Some(listed) = listed else {
            warn!(%game, "this game cannot leave the console now");
            self.tell_of(&device, |name| News::GameNotSent(game, name));
            return;
        };
        self.sent.out.insert((device, listed.key.clone()));
        self.say(device, &Word::Sends(Box::new(listed)));
    }

    /// News of a console, unless it left the home meanwhile.
    fn tell_of(&self, console: &PublicKey, news: impl FnOnce(String) -> News) {
        if let Some(name) = self.console_name(console) {
            self.tell(Report::News(news(name)));
        }
    }

    /// The name of another console, of the home or of a friend; none for any other device.
    pub(super) fn console_name(&self, key: &PublicKey) -> Option<String> {
        let devices = self.library.home_devices().unwrap_or_else(|error| {
            error!(%error, "cannot read the devices of the home");
            Vec::new()
        });
        let friends = self.library.friends().unwrap_or_else(|error| {
            error!(%error, "cannot read the consoles of friends");
            Vec::new()
        });
        let of_home = devices
            .into_iter()
            .map(|known| known.device)
            .find(|device| device.key == *key && device.kind == DeviceKind::Console)
            .map(|device| device.name);
        let of_friend = friends.into_iter().find(|friend| friend.key == *key);
        of_home.or(of_friend.map(|friend| friend.name))
    }

    fn say(&mut self, to: PublicKey, word: &Word) {
        let game = match word {
            Word::Sends(listed) => Some(listed.key.clone()),
            _ => None,
        };
        let body = match serde_json::to_string(word) {
            Ok(body) => body,
            Err(error) => {
                error!(%error, "a word about a game cannot be written");
                return self.word_said(to, game, false);
            }
        };
        let service = SERVICE.to_owned();
        let Some(client) = self.client() else {
            return self.word_said(to, game, false);
        };
        let asked = client.request(&to, Request::Ask { service, body });
        let answer = asked.map(move |answer| {
            let is_heard = is_done(&answer, |answer| matches!(answer, peer::Answer::Told(_)));
            Answer::WordSaid(to, game, is_heard)
        });
        self.awaited_answers.push(answer.boxed());
    }

    /// Another console heard a word or not, about sending it `game` if there is one.
    pub(super) fn word_said(&mut self, to: PublicKey, game: Option<GameKey>, is_heard: bool) {
        if let Some(game) = game.filter(|_| !is_heard) {
            self.not_sent(to, game);
        }
    }

    fn not_sent(&mut self, to: PublicKey, game: GameKey) {
        let id = game.game;
        if self.sent.out.remove(&(to, game)) {
            self.tell_of(&to, |name| News::GameNotSent(id, name));
        }
    }

    pub(super) fn hear_word(&mut self, from: PublicKey, word: Word) {
        let Some(name) = self.console_name(&from) else {
            warn!(%from, "a device that is no console speaks of a game");
            return;
        };
        match word {
            Word::Sends(game) => self.game_proposed(from, &name, *game),
            Word::Asks(game) => {
                if self.sent.out.contains(&(from, game.clone())) {
                    self.tell(Report::News(News::GameProposed(game.game, name)));
                }
            }
            Word::Takes(game) => {
                if self.sent.out.contains(&(from, game.clone())) {
                    self.give(from, game);
                }
            }
            Word::DoesNotTake(game, why) => {
                let id = game.game;
                if !self.sent.out.remove(&(from, game)) {
                    return;
                }
                self.tell(Report::News(match why {
                    Why::Declined => News::GameNotTaken(id, name, NotTaken::Declined),
                    Why::AlreadyHere => News::GameNotTaken(id, name, NotTaken::AlreadyThere),
                    Why::CannotRun => News::GameNotTaken(id, name, NotTaken::CannotRun),
                    Why::Failed => News::GameNotSent(id, name),
                }));
            }
        }
    }

    /// The player there takes the game: their console may get it from here.
    fn give(&mut self, to: PublicKey, game: GameKey) {
        let Some(client) = self.client() else {
            return self.not_sent(to, game);
        };
        let taken = client.request(&to, Request::TakeGame(game.clone()));
        let answer = taken.map(move |answer| {
            let is_taken = is_done(&answer, |answer| matches!(answer, peer::Answer::Yes));
            Answer::GameTaken(to, game, is_taken)
        });
        self.awaited_answers.push(answer.boxed());
    }

    pub(super) fn game_taken(&mut self, by: PublicKey, game: GameKey, is_taken: bool) {
        if !is_taken {
            return self.not_sent(by, game);
        }
        let id = game.game;
        if self.sent.out.remove(&(by, game)) {
            info!(game = %id, "another console takes a game");
            self.tell_of(&by, |name| News::GameSent(id, name));
        }
    }

    fn game_proposed(&mut self, from: PublicKey, name: &str, mut game: ListedGame) {
        let key = game.key.clone();
        game.title = sanitize_title(&game.title);
        info!(game = %key.game, %name, "a console sends a game");
        let is_known = |system: SystemId| (self.runs)().contains(&system);
        let runs = game.save_format.is_none() && game.system.parse().is_ok_and(is_known);
        let state = self
            .library
            .game_known_as(&key.game)
            .and_then(|here| Ok((here.is_some(), self.library.wanted_games()?)));
        let refusal = match state {
            Ok((true, _)) => Some(Why::AlreadyHere),
            // The player said yes before.
            Ok((false, wanted)) if wanted.contains(&key) => return self.take(from, &game),
            Ok(_) if !runs => Some(Why::CannotRun),
            Ok(_) => None,
            Err(error) => {
                error!(%error, "cannot tell whether a game that is sent is here");
                Some(Why::Failed)
            }
        };
        if let Some(why) = refusal {
            return self.say(from, &Word::DoesNotTake(key, why));
        }
        // The last one that a console sends is the one that its player means.
        self.sent.proposed.retain(|proposed| proposed.from != from);
        self.sent.proposed.push(Proposed { from, game });
        self.say(from, &Word::Asks(key));
        self.tell_proposed();
    }

    /// The player answers for the game that `from` sends.
    pub(super) fn answer_proposed(
        &mut self,
        from: DeviceId,
        game: GameId,
        version: VersionId,
        takes: bool,
    ) {
        let (from, key) = (key(from), key_of(game, version));
        let mut proposed = self.sent.proposed.iter();
        let place = proposed.position(|it| it.from == from && it.game.key == key);
        let Some(place) = place else {
            // Its console left meanwhile, or sends another one.
            if takes {
                self.tell(Report::News(News::NotChanged));
            }
            return;
        };
        let game = self.sent.proposed.remove(place).game;
        self.tell_proposed();
        if takes {
            self.take(from, &game);
        } else {
            self.say(from, &Word::DoesNotTake(key, Why::Declined));
        }
    }

    /// Has `game`, to which the player agreed, come from the console that sends it.
    fn take(&mut self, from: PublicKey, game: &ListedGame) {
        let word = if self.expect_from(from, game) {
            Word::Takes(game.key.clone())
        } else {
            self.tell(Report::News(News::NotChanged));
            Word::DoesNotTake(game.key.clone(), Why::Failed)
        };
        self.say(from, &word);
    }

    fn tell_proposed(&self) {
        let games = self.sent.proposed.iter().map(|proposed| ProposedGame {
            from: device_id(&proposed.from),
            console: self.console_name(&proposed.from).unwrap_or_default(),
            game: proposed.game.key.game,
            version: version_id(&proposed.game.key),
            title: proposed.game.title.clone(),
            cover: self.cover_of(&proposed.game.key.game),
            size: proposed.game.size,
        });
        self.tell(Report::Proposed(games.collect()));
    }

    /// Nothing goes to these consoles, nor comes from them, until they are back.
    pub(super) fn forget_sent(&mut self, is_away: impl Fn(&PublicKey) -> bool) {
        for (device, game) in self.sent.out.clone() {
            if is_away(&device) {
                self.not_sent(device, game);
            }
        }
        let before = self.sent.proposed.len();
        self.sent
            .proposed
            .retain(|proposed| !is_away(&proposed.from));
        if self.sent.proposed.len() != before {
            self.tell_proposed();
        }
    }
}

fn is_done(
    answer: &Result<peer::Answer, RequestError>,
    is_yes: impl Fn(&peer::Answer) -> bool,
) -> bool {
    match answer {
        Ok(answer) if is_yes(answer) => true,
        Ok(answer) => {
            warn!(?answer, "a console does not take a word about a game");
            false
        }
        Err(error) => {
            warn!(%error, "a console does not hear of a game");
            false
        }
    }
}
