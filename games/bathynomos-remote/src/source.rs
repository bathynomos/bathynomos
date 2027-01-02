//! Where a game is played. The rest of the engine knows nothing else of the computer: what
//! shows the picture, plays the sound and answers the shell is the same for every source.

use std::sync::Arc;

pub use bathynomos_gamestream::interruption::Interruption;
pub use bathynomos_gamestream::stream::{
    CONTROLLERS, Codec, Controller, ControllerState, End, Family, Opening, Receiver, Settings,
    button,
};

/// A game of a computer. It has a thread of its own, on which its answers may take their time.
pub trait Source: Send {
    /// Opens the game, whose picture and sound go to `receiver` from then on. It gives up soon
    /// after `interruption` is asked for.
    fn open(
        &mut self,
        opening: Opening,
        settings: &Settings,
        receiver: Arc<dyn Receiver>,
        interruption: &Interruption,
    ) -> Result<Box<dyn Link>, Failure>;

    /// Closes the game on the computer, and nothing else. No link to it is open.
    fn quit(&mut self) -> Result<(), Failure>;
}

/// A game that is played. Dropping it takes the controllers from the game, then ends the link,
/// and leaves the game open on the computer.
pub trait Link {
    /// Gives the game a controller, `number` from 0, or changes what it is.
    fn connect(&mut self, number: u8, controller: Controller);

    /// Tells what is held on a controller that the game has.
    fn send(&mut self, number: u8, state: ControllerState);

    /// Takes a controller from the game.
    fn disconnect(&mut self, number: u8);
}

/// Why a source did not do what it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The computer is off, not on this network, or another has its address.
    Unreachable,
    /// The computer no longer knows the console.
    NotPaired,
    /// It has the game no longer, or could not start it or show it.
    NotShown,
    /// It has another game open.
    OtherGame,
    /// It was to have this one open, and has none.
    NothingOpen,
}

#[derive(Debug)]
pub struct Failure {
    pub reason: Reason,
    /// For the journal.
    pub error: anyhow::Error,
}
