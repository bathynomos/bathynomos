//! The commands that the game sends to the controllers and to the cartridge's save chip, over the
//! bus they share.
//!
//! The console's lock-out processor (PIF) takes them in blocks of 64 bytes: for each device in turn
//! the bytes to send, the bytes expected, the command, then room for the answer.

/// The bytes of a block.
pub const BLOCK: usize = 64;
pub type Block = [u8; BLOCK];

/// The device after the four controllers.
const CARTRIDGE: usize = 4;

const SKIP_DEVICE: u8 = 0x00;
const PADDING: u8 = 0xFF;
const END: u8 = 0xFE;
/// The last byte of a block that holds commands.
const COMMANDS: u8 = 0x01;

/// Where the block of [`read_controllers`] holds the answer of the first controller; that of the
/// next one is 8 bytes further.
pub const ANSWERS_AT: usize = 4;
/// The byte of that block in which the console sets the highest bit when no controller answers.
pub const EXPECTED_AT: usize = 2;
/// Where the blocks of [`read_eeprom`] and [`read_pak`] hold the answer.
pub const READ_AT: usize = 8;

/// The address of the motor of a Rumble Pak, a byte of which runs it or stops it, and that of what
/// it answers with. A Controller Pak has its memory below them.
const MOTOR: u16 = 0xC000;
const PROBE: u16 = 0x8000;

fn block(commands: &[&[u8]]) -> Block {
    let mut block = [0; BLOCK];
    let bytes = commands.iter().copied().flatten().chain([&END]);
    for (to, &byte) in block.iter_mut().zip(bytes) {
        *to = byte;
    }
    block[BLOCK - 1] = COMMANDS;
    block
}

/// The buttons and the stick of each controller.
pub fn read_controllers() -> Block {
    const PLAYER: &[u8] = &[
        PADDING, 0x01, 0x04, 0x01, PADDING, PADDING, PADDING, PADDING,
    ];
    block(&[PLAYER; crate::PLAYERS])
}

/// The first 8 bytes of the save chip.
pub fn read_eeprom() -> Block {
    block(&[
        &[SKIP_DEVICE; CARTRIDGE],
        &[0x02, 0x08, 0x04, 0x00],
        &[PADDING; 8],
    ])
}

pub fn write_eeprom(data: &[u8; 8]) -> Block {
    block(&[
        &[SKIP_DEVICE; CARTRIDGE],
        &[0x0A, 0x01, 0x05, 0x00],
        data,
        &[PADDING],
    ])
}

/// 32 bytes of the pak in the first controller.
pub fn read_pak(address: u16) -> Block {
    let [high, low] = checked(address);
    block(&[
        &[PADDING; 3],
        &[0x03, 0x21, 0x02, high, low],
        &[PADDING; 33],
    ])
}

pub fn write_pak(player: usize, address: u16, data: &[u8; 32]) -> Block {
    let [high, low] = checked(address);
    block(&[
        &[SKIP_DEVICE; crate::PLAYERS][..player],
        &[0x23, 0x01, 0x03, high, low],
        data,
        &[PADDING],
    ])
}

/// Makes the Rumble Pak of `player` ready.
pub fn wake_motor(player: usize) -> Block {
    write_pak(player, PROBE, &[0x80; 32])
}

pub fn run_motor(player: usize, runs: bool) -> Block {
    write_pak(player, MOTOR, &[runs.into(); 32])
}

/// The address of a block of 32 bytes in a pak, with its check code in the five lowest bits.
fn checked(address: u16) -> [u8; 2] {
    /// What each bit of the address adds to the code, from the lowest.
    const CODES: [u16; 11] = [
        0x15, 0x1F, 0x0B, 0x16, 0x19, 0x07, 0x0E, 0x1C, 0x0D, 0x1A, 0x01,
    ];
    let code = (0..)
        .zip(CODES)
        .filter(|(bit, _)| address >> (5 + bit) & 1 != 0)
        .fold(0, |code, (_, part)| code ^ part);
    (address | code).to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_of_a_pak_carries_the_check_code_that_the_games_send() {
        assert_eq!(checked(PROBE), [0x80, 0x01]);
        assert_eq!(checked(MOTOR), [0xC0, 0x1B]);
    }
}
