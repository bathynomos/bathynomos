//! Test support: a Nintendo 64 game written for the tests in the console's machine code.
//!
//! At boot it looks for its signature in the save memory it is made for: when it is there, the
//! background is [`AGAIN`], otherwise the game writes it and the background is [`FIRST`]. Each
//! picture is drawn by the console's drawing processor (RDP) from a list that its signal processor
//! (RSP) sends: coloured bars, a triangle, a rectangle that changes at each picture, and a row of
//! squares per controller that shows its buttons. A controller shakes while its Z button is held,
//! and a tone plays.
//!
//! A cartridge starts with the program that sets the console up and loads the game, which on the
//! games that were sold is the console maker's own. This one is written for these tests.
//! It sets up neither the memory chips nor the processor's caches, so it runs in emulators only.

mod cartridge;
mod joybus;
mod picture;
mod program;
mod sound;

pub use picture::{
    BAR_WIDTH, BARS, BARS_AT, BARS_HEIGHT, BUTTON_PITCH, BUTTON_SIZE, BUTTONS_AT, OVERSCAN,
    OVERSCAN_COLUMNS, OVERSCAN_LINES, PLAYER_PITCH, PRESSED, PULSE_AT, PULSE_SIZE, RELEASED, Rgb,
    TRIANGLE, TRIANGLE_AT, TRIANGLE_SIZE, WIDTH,
};
pub use program::{AGAIN, FIRST, SIGNATURE};
pub use sound::TONE_FREQUENCY;

/// The controllers that the console takes.
pub const PLAYERS: usize = 4;

/// The signal of the television that the game is made for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Television {
    Ntsc,
    Pal,
}

impl Television {
    /// Lines of the console's picture.
    pub fn lines(self) -> u32 {
        match self {
            Self::Ntsc => 240,
            Self::Pal => 288,
        }
    }
}

/// Where the game keeps its signature.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Save {
    /// The save chip of the cartridge that takes commands.
    Eeprom,
    /// The battery RAM of the cartridge. The game also writes there, at each picture, what each
    /// controller answers: the 32 bits after byte [`CONTROLLERS_AT`] are those of the first one.
    Sram,
    /// The memory card in the first controller.
    ControllerPak,
}

/// Where the battery RAM holds what the controllers answer: for each, its buttons in 16 bits, A
/// first, then the position of its stick, X and Y as signed bytes. All bits are set for one that is
/// not connected.
pub const CONTROLLERS_AT: usize = 8;

/// A version of the game.
#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub television: Television,
    pub save: Save,
    /// Whether each field of the television's picture shows the lines that the other does not.
    pub interlaced: bool,
}

impl Game {
    /// The file of the cartridge, in the order of the console's bytes (`.z64`).
    pub fn rom(self) -> anyhow::Result<Vec<u8>> {
        cartridge::cartridge(self, &program::program(self)?)
    }

    /// Lines of the game's picture in the console's memory.
    fn drawn_lines(self) -> u32 {
        self.television.lines() * self.fields()
    }

    /// The fields that one picture is made of.
    fn fields(self) -> u32 {
        if self.interlaced { 2 } else { 1 }
    }
}
