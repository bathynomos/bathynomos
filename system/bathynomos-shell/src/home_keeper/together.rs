//! The games of two consoles that play together
//! ([ADR 0088](../../../../docs/adr/0088-play-together.md)).
//!
//! A console tells the others of its open game once that game looks for another one, or its
//! player does. Those with a game open that speaks the same answer with theirs. Each player then
//! agrees or not, and the games are linked once both did. The consoles say so with a [`Word`],
//! as for the games that are sent.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, PoisonError};

use bathynomos_library::{ProfileName, is_shown_look, shown_title};
use bathynomos_peer::{self as peer, PlayerLook, PublicKey, RequestError};
use futures_util::FutureExt as _;
use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use super::{Answer, Keeper, device_id, key, name_of_look};
use crate::home_devices::{DeviceId, LinkEnd, Named, NotLinked, OpenGame, Partner, Report};

/// The name of the service that takes a [`Word`].
pub(super) const SERVICE: &str = "play-together";

/// What a console tells another of its open game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Word {
    /// This one can be linked.
    Open {
        game: Offer,
        /// Whether the one told is to tell its own again: it may have lost this console from
        /// sight, and forgotten its game, unseen from here.
        asks: bool,
    },
    /// The one told of before no longer can.
    Closed,
    /// The player agrees to play.
    Agrees,
    /// The player does not, or no longer does.
    Declines,
    /// The player no longer agrees, now that the one told declined.
    TakesBack,
    /// The games could not be linked.
    Failed,
}

/// An [`OpenGame`], as it crosses the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offer {
    protocol: String,
    title: String,
    player: PlayerLook,
    seeks: bool,
}

impl From<OpenGame> for Offer {
    fn from(game: OpenGame) -> Self {
        let (name, number) = match game.player.name {
            ProfileName::Chosen(name) => (Some(name), None),
            ProfileName::Default(number) => (None, Some(number)),
        };
        Self {
            protocol: game.protocol,
            title: game.title,
            player: PlayerLook {
                name,
                number,
                avatar: game.player.avatar,
            },
            seeks: game.seeks,
        }
    }
}

impl Offer {
    /// What is shown of it; `None` for what no console says of a player.
    fn shown(self) -> Option<OpenGame> {
        is_shown_look(&self.player).then(|| OpenGame {
            protocol: self.protocol,
            title: shown_title(&self.title),
            player: Named {
                avatar: self.player.avatar.clone(),
                name: name_of_look(self.player),
            },
            seeks: self.seeks,
        })
    }
}

/// The end of a link for the console that the player agreed to play with, which takes it.
#[derive(Clone, Default)]
pub(super) struct Seat(Arc<Mutex<Option<(PublicKey, OwnedFd)>>>);

impl Seat {
    /// The end, if it is for `console` and still here.
    pub(super) fn take(&self, console: &PublicKey) -> Option<OwnedFd> {
        let mut seat = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, socket) = seat.take_if(|(with, _)| with == console)?;
        Some(socket)
    }

    fn set(&self, seat: Option<(PublicKey, OwnedFd)>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = seat;
    }
}

#[derive(Default)]
pub(super) struct Together {
    /// The open game of this console, if it can be linked.
    game: Option<OpenGame>,
    /// Whether the player looks for someone to play with.
    is_looking: bool,
    /// The consoles that know of that game.
    told: BTreeSet<PublicKey>,
    /// The open games of the other consoles that told of theirs.
    others: BTreeMap<PublicKey, Other>,
    /// The console that the player agreed to play with, and the end of the link for the game.
    agreed: Option<(PublicKey, OwnedFd)>,
    /// The other end.
    pub(super) seat: Seat,
    /// What each console is being told.
    unheard: BTreeMap<PublicKey, Unheard>,
}

/// Words in order, the first of which is on its way.
#[derive(Default)]
struct Unheard {
    words: VecDeque<Word>,
    /// Whether that one is said for the second time, and the last.
    is_again: bool,
}

struct Other {
    game: OpenGame,
    agrees: bool,
}

impl<R: Fn(Report)> Keeper<R> {
    /// The game that is open here and can be linked is not what it was.
    pub(super) fn open_to_play(&mut self, game: Option<OpenGame>) {
        if self.together.game == game {
            return;
        }
        let protocol = |game: &Option<OpenGame>| game.as_ref().map(|game| game.protocol.clone());
        let is_another = protocol(&self.together.game) != protocol(&game);
        self.together.game = game;
        if is_another {
            self.withdraw();
            self.tell_partners();
        }
        if self.together.game.is_some() {
            self.tell_open_game();
        } else {
            for console in std::mem::take(&mut self.together.told) {
                self.say_together(console, Word::Closed);
            }
        }
    }

    pub(super) fn look_for_partners(&mut self, is_looking: bool) {
        self.together.is_looking = is_looking;
        if is_looking {
            self.tell_open_game();
        }
    }

    /// Tells every console of the open game while another one is looked for, and otherwise
    /// those that know of it or have one to play with.
    fn tell_open_game(&mut self) {
        let mut consoles_to_tell = self.together.told.clone();
        if self.looks_for_game() {
            let online = self.online.iter().copied();
            let consoles = online.filter(|key| self.console_name(key).is_some());
            consoles_to_tell.extend(consoles);
        }
        consoles_to_tell.extend(self.partners().map(|(console, _)| *console));
        for console in consoles_to_tell {
            let asks = self.together.told.insert(console);
            self.show_open_game_to(console, asks);
        }
    }

    fn looks_for_game(&self) -> bool {
        let game = self.together.game.as_ref();
        game.is_some_and(|game| game.seeks || self.together.is_looking)
    }

    /// A console that just came may have someone to play with.
    pub(super) fn tell_open_game_to(&mut self, console: PublicKey) {
        if self.looks_for_game() && self.console_name(&console).is_some() {
            self.together.told.insert(console);
            self.show_open_game_to(console, true);
        }
    }

    fn show_open_game_to(&mut self, console: PublicKey, asks: bool) {
        if let Some(game) = self.together.game.clone() {
            let game = game.into();
            self.say_together(console, Word::Open { game, asks });
        }
    }

    /// The games of the other consoles that the open one can be linked to.
    fn partners(&self) -> impl Iterator<Item = (&PublicKey, &Other)> {
        let own = self.together.game.as_ref();
        let others = self.together.others.iter();
        others.filter(move |(_, other)| own.is_some_and(|own| own.protocol == other.game.protocol))
    }

    fn is_partner(&self, console: &PublicKey) -> bool {
        self.partners().any(|(partner, _)| partner == console)
    }

    /// Says `word` once the ones before are heard: two that leave together may arrive in any
    /// order.
    fn say_together(&mut self, to: PublicKey, word: Word) {
        let unheard = self.together.unheard.entry(to).or_default();
        unheard.words.push_back(word);
        if unheard.words.len() == 1 {
            self.say_next(to);
        }
    }

    fn say_next(&mut self, to: PublicKey) {
        let unheard = self.together.unheard.get(&to);
        let Some(word) = unheard.and_then(|unheard| unheard.words.front()).cloned() else {
            self.together.unheard.remove(&to);
            return;
        };
        let asked = self.ask_service(&to, SERVICE, &word);
        let answer = asked.map(move |is_heard| Answer::TogetherSaid(to, word, is_heard));
        self.awaited_answers.push(answer.boxed());
    }

    /// Another console heard a word or not. One connection that gives way to another loses what
    /// it carried, so the word is said again.
    pub(super) fn together_said(&mut self, to: PublicKey, word: &Word, is_heard: bool) {
        let Some(unheard) = self.together.unheard.get_mut(&to) else {
            return;
        };
        unheard.is_again = !is_heard && !unheard.is_again;
        if !unheard.is_again {
            unheard.words.pop_front();
            if *word == Word::Agrees && !is_heard && self.is_agreed_with(&to) {
                self.not_linked(NotLinked::Failed);
            }
        }
        self.say_next(to);
    }

    fn is_agreed_with(&self, console: &PublicKey) -> bool {
        let agreed = self.together.agreed.as_ref();
        agreed.is_some_and(|(with, _)| with == console)
    }

    pub(super) fn hear_together(&mut self, from: PublicKey, word: Word) {
        if self.console_name(&from).is_none() {
            warn!(%from, "a device that is no console speaks of an open game");
            return;
        }
        match word {
            Word::Open { game, asks } => self.hear_of_game(from, game, asks),
            Word::Closed => self.forget_partners(|console| *console == from),
            Word::Agrees => self.hear_agreement(from),
            Word::Declines => self.hear_refusal(from, NotLinked::Declined),
            Word::Failed => self.hear_refusal(from, NotLinked::Failed),
            Word::TakesBack => self.partner_is_done(from),
        }
    }

    fn hear_of_game(&mut self, from: PublicKey, offer: Offer, asks: bool) {
        let Some(game) = offer.shown() else {
            warn!(%from, "a console tells of a player who cannot be shown");
            return;
        };
        let before = self.together.others.get(&from);
        let agrees = before.is_some_and(|other| other.agrees);
        self.together.others.insert(from, Other { game, agrees });
        self.tell_partners();
        if self.is_partner(&from) && (self.together.told.insert(from) || asks) {
            self.show_open_game_to(from, false);
        }
    }

    fn hear_agreement(&mut self, from: PublicKey) {
        if !self.is_partner(&from) {
            return self.say_together(from, Word::Failed);
        }
        // Once the player here agreed, they are asked nothing more.
        if !self.is_agreed_with(&from) && !self.may_ask(from) {
            warn!(%from, "a console asks too often");
            return self.say_together(from, Word::Declines);
        }
        self.partner_agrees(from, true);
        self.link_if_both_agree(from);
    }

    fn hear_refusal(&mut self, from: PublicKey, why: NotLinked) {
        self.partner_is_done(from);
        if self.is_agreed_with(&from) {
            // That console may have heard the agreement after it refused.
            self.say_together(from, Word::TakesBack);
            self.not_linked(why);
        }
    }

    fn partner_agrees(&mut self, console: PublicKey, agrees: bool) {
        if let Some(other) = self.together.others.get_mut(&console) {
            other.agrees = agrees;
            self.tell_partners();
        }
    }

    /// Neither player is asked about the other again until that one's game seeks anew.
    fn partner_is_done(&mut self, console: PublicKey) {
        if let Some(other) = self.together.others.get_mut(&console) {
            other.game.seeks = false;
        }
        self.partner_agrees(console, false);
    }

    /// The player agrees to play with the one of `console`, or does not, or no longer does.
    pub(super) fn answer_partner(&mut self, console: DeviceId, agrees: bool) {
        let console = key(console);
        if !agrees {
            if self.is_agreed_with(&console) {
                self.leave_seat();
            }
            self.partner_is_done(console);
            return self.say_together(console, Word::Declines);
        }
        self.withdraw();
        let ends = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        );
        let (own, other) = match ends {
            Ok(ends) if self.is_partner(&console) => ends,
            Ok(_) => return self.not_linked(NotLinked::Failed),
            Err(error) => {
                error!(%error, "two games cannot be linked");
                return self.not_linked(NotLinked::Failed);
            }
        };
        self.together.seat.set(Some((console, other)));
        self.together.agreed = Some((console, own));
        self.say_together(console, Word::Agrees);
        self.link_if_both_agree(console);
    }

    /// Links the games, which the console with the lower key does alone.
    fn link_if_both_agree(&mut self, console: PublicKey) {
        let other = self.together.others.get(&console);
        let do_both = self.is_agreed_with(&console) && other.is_some_and(|other| other.agrees);
        if !do_both || self.number_beside(&console) != Some(0) {
            return;
        }
        let Some(socket) = self.together.seat.take(&console) else {
            // The link is on its way.
            return;
        };
        let Some(client) = self.client() else {
            return self.not_linked(NotLinked::Failed);
        };
        let linked = client.link(&console, String::new(), socket);
        let answer = linked.map(move |answer| Answer::GamesLinked(console, is_linked(&answer)));
        self.awaited_answers.push(answer.boxed());
    }

    /// The number of this console in a link with `console`.
    fn number_beside(&self, console: &PublicKey) -> Option<u16> {
        match self.library.home_key() {
            Ok(own) => Some(u16::from(own > *console)),
            Err(error) => {
                error!(%error, "cannot read the key of this console");
                None
            }
        }
    }

    /// The programs of both consoles carry the packets of the games, or could not.
    pub(super) fn games_linked(&mut self, console: PublicKey, are_linked: bool) {
        if !self.is_agreed_with(&console) {
            return;
        }
        let number = self.number_beside(&console).filter(|_| are_linked);
        let Some(number) = number else {
            self.say_together(console, Word::Failed);
            return self.not_linked(NotLinked::Failed);
        };
        if let Some((_, socket)) = self.together.agreed.take() {
            info!(number, "two consoles play together");
            self.trust_again(console);
            self.partner_is_done(console);
            let end = LinkEnd::new(socket, number);
            self.tell(Report::PlaysWith(device_id(&console), end));
        }
    }

    /// The player waits for nobody any more.
    fn not_linked(&mut self, why: NotLinked) {
        if let Some((console, _)) = self.together.agreed {
            self.partner_is_done(console);
        }
        self.leave_seat();
        self.tell(Report::PlaysAlone(why));
    }

    fn leave_seat(&mut self) {
        self.together.agreed = None;
        self.together.seat.set(None);
    }

    /// The player no longer agrees with the console they chose, if there is one.
    fn withdraw(&mut self) {
        if let Some((console, _)) = self.together.agreed.take() {
            self.leave_seat();
            self.partner_is_done(console);
            self.say_together(console, Word::Declines);
        }
    }

    /// These consoles have no game to play with any more.
    pub(super) fn forget_partners(&mut self, is_gone: impl Fn(&PublicKey) -> bool) {
        self.together.others.retain(|console, _| !is_gone(console));
        self.tell_partners();
        let agreed = self.together.agreed.as_ref().map(|(console, _)| *console);
        if agreed.is_some_and(|console| is_gone(&console)) {
            self.not_linked(NotLinked::Failed);
        }
    }

    /// These consoles are away: they will know nothing of the open game once back.
    pub(super) fn forget_told(&mut self, is_away: impl Fn(&PublicKey) -> bool) {
        self.together.told.retain(|console| !is_away(console));
        self.together.unheard.retain(|console, _| !is_away(console));
        self.forget_partners(is_away);
    }

    fn tell_partners(&self) {
        let partners = self.partners().map(|(console, other)| Partner {
            device: device_id(console),
            console: self.console_name(console).unwrap_or_default(),
            game: other.game.clone(),
            agrees: other.agrees,
        });
        self.tell(Report::Partners(partners.collect()));
    }
}

fn is_linked(answer: &Result<peer::Answer, RequestError>) -> bool {
    match answer {
        Ok(peer::Answer::Done) => true,
        Ok(answer) => {
            warn!(?answer, "a console does not link its game");
            false
        }
        Err(error) => {
            warn!(%error, "two games cannot be linked");
            false
        }
    }
}
