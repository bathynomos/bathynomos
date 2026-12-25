//! The computers of the player whose games are played here: finding and pairing them, what
//! they offer, and the steps of a start
//! ([ADR 0066](../../../docs/adr/0066-games-of-a-computer.md)).
//!
//! The state asks with [`Request`]s, answered by [`Event`]s as
//! [`Input::Computers`](crate::state::Input::Computers). The game of a computer is started,
//! left and closed as any other, by the supervisor, which tells what comes before its engine
//! with [`StartStep`]s.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::time::Instant;

pub use hearth_library::{ComputerId, PairedComputer};

/// Where a computer answers, unless its owner chose otherwise.
const DEFAULT_PORT: u16 = 47989;

/// Reads the address of a computer as the player typed it, with its port or without.
pub fn typed_address(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    text.parse().ok().or_else(|| {
        let address: IpAddr = text.parse().ok()?;
        Some(SocketAddr::new(address, DEFAULT_PORT))
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Request {
    /// The page that adds a computer opened: looks for those of the network again and again,
    /// each time answered by [`Event::Found`].
    Find,
    StopFinding,
    /// Pairs with the computer at this address, in place of any pairing under way. Answered by
    /// [`Event::Digits`], then by [`Event::Paired`] or [`Event::PairingFailed`].
    Pair {
        address: SocketAddr,
        /// The computer that the player pairs again, whose games the new pairing takes over.
        /// One that is still itself is known without it.
        again: Option<ComputerId>,
    },
    /// The page of the pairing closed. Nothing answers.
    StopPairing,
    /// The page of its games opened: asks a computer what it offers, and wakes nothing.
    /// Answered by [`Event::Offered`], then by an [`Event::Cover`] for each cover.
    Games {
        computer: ComputerId,
    },
    /// That page closed: its covers are deleted. The games asked for are added all the same.
    LeaveGames,
    /// Adds these of the games last offered, by their numbers. Each is reported as an import
    /// does, with [`Report::Imported`](crate::importer::Report::Imported), then
    /// [`Event::Added`] comes.
    Add {
        computer: ComputerId,
        games: Vec<u32>,
    },
    /// Removes a computer with its games, none of which is open. Each is reported with
    /// [`Report::Removed`](crate::importer::Report::Removed), then [`Event::Computers`] comes,
    /// with the computer still there if it could not be removed.
    Forget {
        computer: ComputerId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The paired computers, by name: once at startup, then at each change.
    Computers(Vec<PairedComputer>),
    /// The computers that answer on the network now, by name.
    Found(Vec<FoundComputer>),
    /// The four digits to type on the computer. New ones come in their place when they
    /// expire.
    Digits(String),
    /// Comes after the [`Event::Computers`] that lists it.
    Paired(ComputerId),
    PairingFailed(PairingFailure),
    /// What a computer offers, in its order.
    Offered {
        computer: ComputerId,
        games: Result<Vec<OfferedGame>, ComputerFailure>,
    },
    /// The cover of a game last offered, an image file that lasts as long as the page.
    Cover {
        computer: ComputerId,
        number: u32,
        file: PathBuf,
    },
    /// How many of the games asked for are in the library now, those that already were
    /// included.
    Added {
        computer: ComputerId,
        games: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FoundComputer {
    pub name: String,
    pub address: SocketAddr,
    /// The computer that it is, when the console is paired with it.
    pub paired: Option<ComputerId>,
}

/// A game, or another program, that a computer offers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OfferedGame {
    pub number: u32,
    pub title: String,
    /// Whether it is in the library.
    pub added: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PairingFailure {
    /// Nothing answers at this address as a computer does.
    Unreachable,
    /// The digits typed on the computer were others.
    WrongDigits,
    Other,
}

/// Why a paired computer did not answer a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComputerFailure {
    /// It is off, asleep or not on this network.
    Unreachable,
    /// It no longer knows the console, or is no longer the same: it has to be paired again.
    NotPaired,
    Other,
}

/// How far the start of a game of a computer is before its engine runs. The start ends with
/// [`StartStep::Failed`], or as that of any other game does. Until then
/// [`Effect::StopGame`](crate::state::Effect::StopGame) gives it up.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StartStep {
    /// Asks the computer what is open on it, or closes that once the player accepts.
    Asking,
    /// Wakes it, for a minute at most.
    Waking {
        computer: ComputerId,
        since: Instant,
    },
    /// Another game is open there. Waits for
    /// [`Effect::CloseOtherGame`](crate::state::Effect::CloseOtherGame), or for the start to be
    /// given up.
    OtherOpen {
        /// None when the computer does not tell.
        title: Option<String>,
    },
    Failed(StartFailure),
}

/// Why a game of a computer did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartFailure {
    /// It did not answer, not even once woken.
    Computer(ComputerFailure),
    /// It no longer offers the game.
    NotOffered,
    /// It cannot show the game, or could not start it.
    CannotShow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_typed_with_its_port_or_without() {
        let usual = Some(([192, 168, 1, 20], DEFAULT_PORT).into());
        assert_eq!(typed_address("192.168.1.20"), usual);
        assert_eq!(typed_address(" 192.168.1.20 "), usual);
        assert_eq!(
            typed_address("192.168.1.20:5000"),
            Some(([192, 168, 1, 20], 5000).into())
        );
        for text in ["", "192.168.1", "office", "192.168.1.20:"] {
            assert_eq!(typed_address(text), None, "{text}");
        }
    }
}
