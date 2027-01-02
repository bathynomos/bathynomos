//! Test support: a game for the Dreamcast, written for the tests in the machine code of its
//! processor. It plays a tone, keeps a save, draws on the screen of its memory unit, shows what its controllers tell and makes the
//! first one vibrate.

mod code;
mod data;
mod disc;

/// A colour of the picture, in red, green and blue.
pub type Rgb = [u8; 3];

/// What the game writes at the start of its save.
pub const SIGNATURE: [u8; 4] = *b"HRTH";

/// Where the save is in a memory unit, in bytes.
pub const SAVE_AT: usize = 512 * data::BLOCK as usize;

/// The size of the picture.
pub const PICTURE: (u32, u32) = (640, 480);

/// The upper part of the picture, in lines: one colour tells whether the game found its save.
pub const TOP: u32 = 130;

/// The colour of that part in a first run, and in one that finds the save.
pub const FIRST: Rgb = [0xFF, 0, 0];
pub const AGAIN: Rgb = [0, 0, 0xFF];

/// The two, in that order.
pub const TOP_COLOURS: [Rgb; 2] = [FIRST, AGAIN];

/// Under it, a column for each player holds what their controller tells, three bytes in a
/// colour, from top to bottom, as the bus gives it: the answer, what the controller is, then
/// its buttons, triggers and sticks.
pub const PLAYERS: usize = 4;
pub const COLOURS: usize = 6;

/// Which byte of the first column is the number of the disc in the drive, and what it is when
/// there is none.
pub const DISC_AT: usize = 16;
pub const NO_DISC: u8 = 0xFF;

/// Which byte of the first column is the number that the console has for its language.
pub const LANGUAGE_AT: usize = 17;

/// The size of the screen of a memory unit.
pub const CARD_SCREEN: (u32, u32) = (48, 32);

/// Whether the game darkens the point (`x`, `y`) there, from the top left: the upper left quarter.
pub fn is_dark_on_card(x: u32, y: u32) -> bool {
    x < CARD_SCREEN.0 / 2 && y < CARD_SCREEN.1 / 2
}

/// Where a game is sold, which sets the speed of its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    /// 59.94 pictures in a second, on a computer's screen too.
    America,
    /// 50 pictures in a second, on a television.
    Europe,
}

/// What the game does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Course {
    /// Writes its save when it finds none, then plays.
    Plays,
    /// Goes back to the console's menu once it has its save, before the first picture.
    Quits,
    /// Fails, with an instruction that the processor does not have, once it has its save.
    Crashes,
    /// Plays without a save.
    KeepsNothing,
}

/// The game, for one region.
#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub region: Region,
    /// Which of the discs of the game it is, from 0.
    pub disc: u8,
    /// How much the upper part of the picture goes up by at each picture: a colour of four
    /// bytes, whose first one is its opacity.
    pub step: u32,
    pub course: Course,
}

impl Game {
    pub const fn new() -> Game {
        Game {
            region: Region::America,
            disc: 0,
            step: 0,
            course: Course::Plays,
        }
    }

    /// Its disc, as a CHD file.
    pub fn disc(self) -> Vec<u8> {
        disc::chd(self.region, self.disc, &self.program())
    }

    /// Its program and data as they are in memory, from 0x8C010000.
    pub fn program(self) -> Vec<u8> {
        data::with_program(self)
    }
}

impl Default for Game {
    fn default() -> Game {
        Game::new()
    }
}
