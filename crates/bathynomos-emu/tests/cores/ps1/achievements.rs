//! The memory of the console as the conditions of achievements address it, as
//! `tests/cores/achievements.rs` checks for the others.

use anyhow::{Context as _, ensure};
use bathynomos_rcheevos::Console as SeenAs;
use bathynomos_test_ps1::disc::Disc;
use bathynomos_test_ps1::game::Television;

use crate::SERIAL;
use crate::console::Console;

/// Frames for the drive to start and to read the disc.
const START_FRAMES: usize = 360;

/// Bytes that the game writes: where its processor sees the place, where the service does,
/// and the value.
const PLACES: [(u32, u32, u8); 3] = [
    (0x8002_0010, 0x02_0010, 0x11),
    (0x801E_0010, 0x1E_0010, 0x22),
    (0x1F80_0010, 0x20_0010, 0x33),
];

fn write((at, _, value): (u32, u32, u8)) -> [u32; 3] {
    [
        0x3C08_0000 | at >> 16,         // lui $t0, high half of at
        0x2409_0000 | u32::from(value), // li $t1, value
        0xA109_0000 | at & 0xFFFF,      // sb $t1, low half of at($t0)
    ]
}

#[test]
fn the_memory_of_a_playstation() -> anyhow::Result<()> {
    const SPIN: [u32; 2] = [0x1000_FFFF, 0]; // spin: b spin; nop
    let program: Vec<_> = (PLACES.into_iter().flat_map(write).chain(SPIN))
        .flat_map(u32::to_le_bytes)
        .collect();

    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut console = Console::load(&Disc::new(Television::Ntsc.executable(), &program), 1)?;
    console.run(START_FRAMES)?;
    let shown =
        (console.core.console_memory(SeenAs::PlayStation)).context("the core shows no memory")?;
    for (_, address, value) in PLACES {
        let mut read = [0];
        shown.memory.read(address, &mut read);
        ensure!(read == [value], "{read:x?} at {address:#x}, not {value:#x}");
    }
    Ok(())
}
