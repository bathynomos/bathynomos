//! Test support: a game for the Wii U, written for the tests in the machine code of its
//! processor. It plays a tone on the television and another on the GamePad, keeps a save, and
//! shows what the GamePad tells in the colours of the two screens. It has no protection, so
//! that it runs without any key.

mod archive;
mod executable;
mod game;
mod powerpc;
mod triangle;

pub use game::{
    AGAIN, BUTTONS, CRASH, DIALOG, FIRST, KEYBOARD, PAD_TONE, QUIT, SAVE_FILE, SIGNATURE, TITLE,
    TOUCHED, TV_TONE,
};
pub use triangle::TRIANGLE;

/// The game with its description, in the one file that Hearth takes for a Wii U game.
pub fn archive() -> anyhow::Result<Vec<u8>> {
    archive::of(&game::files()?)
}
