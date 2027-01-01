//! Sound that the library encoded, decoded with some of it lost.
//!
//! The library is the one `cargo xtask libraries build` makes, in `BATHYNOMOS_LIBRARIES_DIR`.
#![allow(unsafe_code)]

use std::ffi::{c_int, c_void};
use std::path::PathBuf;
use std::ptr;

use anyhow::{Context as _, Result, ensure};
use bathynomos_decoder::sound::{CHANNELS, Decoder, RATE};

/// 5 ms, as the packets of a game.
const FRAMES: usize = 240;
const APPLICATION_AUDIO: c_int = 2049;

type NewEncoder = unsafe extern "C" fn(i32, c_int, c_int, *mut c_int) -> *mut c_void;
type Encode = unsafe extern "C" fn(*mut c_void, *const i16, c_int, *mut u8, i32) -> i32;

fn library() -> Result<PathBuf> {
    let directory =
        std::env::var_os("BATHYNOMOS_LIBRARIES_DIR").context("BATHYNOMOS_LIBRARIES_DIR")?;
    Ok(PathBuf::from(directory).join("libopus.so"))
}

/// `count` packets of a tone of 500 Hz, at a quarter of the loudest.
fn tone(count: usize) -> Result<Vec<Vec<u8>>> {
    let samples: Vec<i16> = (0..count * FRAMES)
        .flat_map(|frame| {
            let turns = 500.0 * frame as f64 / f64::from(RATE);
            let sample = (turns * std::f64::consts::TAU).sin() * 8192.0;
            [sample as i16; CHANNELS]
        })
        .collect();
    // SAFETY: the functions have these types in the library's header, the sizes are those of
    // the arrays, and the encoder lives as long as the test.
    unsafe {
        let library = libloading::Library::new(library()?)?;
        let new_encoder = library.get::<NewEncoder>(c"opus_encoder_create")?;
        let encode = library.get::<Encode>(c"opus_encode")?;
        let encoder = new_encoder(
            RATE.cast_signed(),
            CHANNELS as c_int,
            APPLICATION_AUDIO,
            ptr::null_mut(),
        );
        ensure!(!encoder.is_null(), "no encoder");
        samples
            .as_chunks::<{ FRAMES * CHANNELS }>()
            .0
            .iter()
            .map(|samples| {
                let mut packet = vec![0; 1500];
                let length = encode(
                    encoder,
                    samples.as_ptr(),
                    FRAMES as c_int,
                    packet.as_mut_ptr(),
                    1500,
                );
                packet.truncate(usize::try_from(length)?);
                Ok(packet)
            })
            .collect()
    }
}

fn loudest(samples: &[i16]) -> u16 {
    samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0)
}

#[test]
fn a_lost_or_damaged_packet_leaves_no_gap() -> Result<()> {
    let mut decoder = Decoder::load(&library()?)?;
    for (number, packet) in tone(60)?.iter().enumerate() {
        let damaged = [0xff];
        let packet = match number {
            30 => None,
            40 => Some(&damaged[..]),
            _ => Some(packet.as_slice()),
        };
        let sound = decoder.decode(packet)?;
        assert_eq!(sound.len(), FRAMES * CHANNELS, "packet {number}");
        // The first ones rise from silence.
        if number > 4 {
            let loudest = loudest(sound);
            assert!(
                (5000..11000).contains(&loudest),
                "packet {number}: {loudest}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_stream_that_starts_with_a_loss_starts_with_silence() -> Result<()> {
    let mut decoder = Decoder::load(&library()?)?;
    assert_eq!(decoder.decode(None)?, [0; FRAMES * CHANNELS]);
    Ok(())
}
