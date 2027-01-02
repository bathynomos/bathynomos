//! The program reads what an application gives it, and survives what strangers wrote.

use std::error::Error as _;
use std::fs::{self, File};
use std::path::Path;

use bathynomos_film_reader::{Error, Film, PROGRAM};
use jpeg_encoder::{ColorType, Encoder};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const WIDTH: usize = 64;
const HEIGHT: usize = 36;
const SECONDS: u8 = 20;

fn open(path: &Path) -> std::io::Result<Film> {
    Film::open(
        Path::new(env!("CARGO_BIN_EXE_bathynomos-film-reader-ffmpeg")),
        File::open(path)?,
    )
}

/// One picture a second, each of them brighter than the one before.
fn film() -> Vec<u8> {
    let mut film = format!("YUV4MPEG2 W{WIDTH} H{HEIGHT} F1:1 Ip A1:1 C420jpeg\n").into_bytes();
    for second in 0..SECONDS {
        film.extend(b"FRAME\n");
        film.resize(film.len() + WIDTH * HEIGHT, second * 10);
        film.resize(film.len() + WIDTH * HEIGHT / 2, 128);
    }
    film
}

/// The header of a FLAC file, with a cover.
fn with_cover(cover: &[u8]) -> Vec<u8> {
    let mut about = vec![0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0];
    // 44100 Hz, two channels of 16 bits.
    about.extend([0x0A, 0xC4, 0x42, 0xF0, 0, 0, 0, 0]);
    about.resize(34, 0);
    let name = b"image/jpeg";
    let mut picture = Vec::new();
    picture.extend(3_u32.to_be_bytes());
    picture.extend((name.len() as u32).to_be_bytes());
    picture.extend(name);
    picture.extend([0; 20]);
    picture.extend((cover.len() as u32).to_be_bytes());
    picture.extend(cover);
    let mut file = b"fLaC".to_vec();
    for (kind, block) in [(0_u32, about), (0x86, picture)] {
        file.extend((kind << 24 | block.len() as u32).to_be_bytes());
        file.extend(block);
    }
    file
}

#[test]
fn a_film_has_a_picture_at_any_moment() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("film");
    fs::write(&path, film())?;
    let mut film = open(&path)?;
    let about = film.about()?;
    assert_eq!(about.length, Some(f64::from(SECONDS)));
    assert!(!about.has_cover && matches!(film.cover(), Err(Error::Missing(_))));
    let picture = film.at(12.0, 32)?;
    assert_eq!((picture.width, picture.height), (32, 18));
    assert!(picture.jpeg.starts_with(&[0xFF, 0xD8, 0xFF]));
    assert_eq!(film.at(12.0, 32)?, picture);
    assert_ne!(film.at(3.0, 32)?, picture);
    assert_eq!(film.telling(1920)?.width, 64);
    // The last one lasts to the end, and past it.
    assert_eq!(film.at(500.0, 32)?, film.at(19.0, 32)?);
    Ok(())
}

#[test]
fn the_cover_of_a_film_is_given_as_it_is() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("film");
    for (size, is_upright) in [((20, 30), true), ((30, 20), false)] {
        let mut cover = Vec::new();
        Encoder::new(&mut cover, 90).encode(&[90; 1800], size.0, size.1, ColorType::Rgb)?;
        fs::write(&path, with_cover(&cover))?;
        let mut film = open(&path)?;
        assert_eq!(film.about()?.has_cover, is_upright);
        assert_eq!(film.cover()?, cover);
    }
    Ok(())
}

#[test]
fn what_is_no_film_is_told_from_what_cannot_be_read() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("film");
    fs::write(&path, "text, which no one can watch")?;
    let mut film = open(&path)?;
    assert!(matches!(film.about(), Err(Error::Missing(_))));
    assert!(matches!(film.at(0.0, 320), Err(Error::Missing(_))));
    // A directory opens, and cannot be read.
    let unread = open(directory.path())?.about();
    assert!(matches!(unread, Err(Error::Unread(_))), "{unread:?}");
    let missing = Film::open(&directory.path().join(PROGRAM), File::open(&path)?);
    assert!(missing.is_err_and(|error| error.source().is_none()));
    Ok(())
}
