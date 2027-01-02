//! The cartridge: its header, the program that loads the game, and the game.

use bathynomos_test_mips::{Assembler, Endian, T0, T1, T2};

use crate::program::{PI, SERIAL, wait_until_clear};
use crate::{Game, Save, Television};

/// The console copies the first 4 KiB of the cartridge to the memory of its signal processor and
/// starts the program that follows the header.
const LOADER_AT: usize = 0x40;
const LOADER_ADDRESS: u32 = 0xA400_0040;
const GAME_AT: usize = 0x1000;

/// Where the game is loaded, in the memory that goes through the processor's caches.
pub const GAME_ADDRESS: u32 = 0x8000_1000;

/// The cartridge in the address space of the parallel interface.
const CARTRIDGE: u32 = 0x1000_0000;
/// The last word of the memory of the console's lock-out processor (PIF).
const PIF_CONTROL: u32 = 0xBFC0_07FC;
const BOOT_IS_OVER: u32 = 0x08;

pub fn cartridge(game: Game, program: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut rom = header(game).to_vec();
    rom.extend(loader(program.len() as u32)?);
    anyhow::ensure!(rom.len() <= GAME_AT, "the loader is too long");
    rom.resize(GAME_AT, 0);
    rom.extend_from_slice(program);
    Ok(rom)
}

fn header(game: Game) -> [u8; LOADER_AT] {
    let mut header = [0; LOADER_AT];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    // The timing of the cartridge's bus, then the speed of the clock.
    put(0x00, &[0x80, 0x37, 0x12, 0x40]);
    put(0x04, &0x0000_000F_u32.to_be_bytes());
    put(0x08, &GAME_ADDRESS.to_be_bytes());
    // The checksum, by which emulators know the games that were sold: this is none of them.
    put(0x10, b"HRTHTEST");
    put(0x20, b"BATHYNOMOS TEST         ");
    // A cartridge of a homebrew game, whose last byte tells its save memory.
    put(0x3B, b"NED");
    put(
        0x3E,
        match game.television {
            Television::Ntsc => b"E",
            Television::Pal => b"P",
        },
    );
    put(
        0x3F,
        &[match game.save {
            Save::ControllerPak => 0x00,
            Save::Eeprom => 0x10,
            Save::Sram => 0x30,
        }],
    );
    header
}

fn loader(length: u32) -> anyhow::Result<Vec<u8>> {
    let mut a = Assembler::new(Endian::Big, LOADER_ADDRESS);
    a.li(T0, PI);
    for (register, value) in [
        (0x00, GAME_ADDRESS & 0x1FFF_FFFF),
        (0x04, CARTRIDGE + GAME_AT as u32),
        (0x0C, length - 1),
    ] {
        a.li(T1, value);
        a.sw(T1, register, T0);
    }
    wait_until_clear(&mut a, PI + 0x10, 0x3);
    a.li(T0, PIF_CONTROL);
    a.li(T1, BOOT_IS_OVER);
    a.sw(T1, 0, T0);
    wait_until_clear(&mut a, SERIAL + 0x18, 0x3);
    a.li(T2, GAME_ADDRESS);
    a.jr(T2);
    a.assemble()
}
