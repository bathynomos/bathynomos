//! The tone: a square wave that the game queues again and again.

use crate::Television;

/// The pitch of the tone in hertz.
pub const TONE_FREQUENCY: u32 = 500;

const SAMPLE_RATE: u32 = 32_000;
/// Longer than one picture, so that the queue of two never runs dry.
const SAMPLES: u32 = 1024;
const HIGH: i16 = 0x2000;

/// The samples, left and right.
pub fn tone() -> Vec<u8> {
    let half_period = SAMPLE_RATE / TONE_FREQUENCY / 2;
    (0..SAMPLES)
        .map(|at| match at / half_period % 2 {
            0 => HIGH,
            _ => -HIGH,
        })
        .flat_map(|sample| [sample; 2])
        .flat_map(i16::to_be_bytes)
        .collect()
}

/// The ticks of the clock of the television's signal between two samples.
pub fn sample_ticks(television: Television) -> u32 {
    let clock = match television {
        Television::Ntsc => 48_681_812,
        Television::Pal => 49_656_530,
    };
    clock / SAMPLE_RATE
}
