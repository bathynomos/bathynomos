//! The disc: a GD-ROM without any file but the game's program, in a CHD file.

use crate::Region;

const SECTOR: usize = 2048;

/// The first sector of the area of high density, where the game is.
pub const START: u32 = 45_000;

/// Where its parts are in that area, in sectors.
const VOLUME: u32 = 16;
const FOLDER: u32 = 18;
const PROGRAM: u32 = 19;

const PROGRAM_NAME: &[u8] = b"1ST_READ.BIN;1";

fn put(image: &mut [u8], at: usize, bytes: &[u8]) {
    image[at..][..bytes.len()].copy_from_slice(bytes);
}

/// A number as ISO 9660 has it, in both orders of bytes.
fn both(number: u32) -> Vec<u8> {
    [number.to_le_bytes(), number.to_be_bytes()].concat()
}

/// The entry of a folder for the file or the folder `name`.
fn record(name: &[u8], sector: u32, size: u32) -> Vec<u8> {
    const IS_FOLDER: u8 = 2;
    let mut record = vec![0; 33];
    put(&mut record, 2, &both(START + sector));
    put(&mut record, 10, &both(size));
    record[25] = if name.len() == 1 { IS_FOLDER } else { 0 };
    put(&mut record, 28, &[1, 0, 0, 1]);
    record[32] = name.len() as u8;
    record.extend(name);
    record.resize(record.len().next_multiple_of(2), 0);
    record[0] = record.len() as u8;
    record
}

/// The area of high density of the disc `number` of the game, from 0.
fn image(region: Region, number: u8, program: &[u8]) -> Vec<u8> {
    let size = PROGRAM as usize * SECTOR + program.len().next_multiple_of(SECTOR);
    let mut image = vec![0; size];
    let discs = number + 1;
    let (areas, screen) = match region {
        Region::America => ("U", 1),
        Region::Europe => ("E", 0),
    };
    let header = format!(
        "SEGA SEGAKATANA SEGA ENTERPRISES0000 GD-ROM{discs}/{discs}  \
         {areas:8}0799A{screen}0 T-0000{number}   V1.00020261225        {:16}{:16}{:128}",
        "1ST_READ.BIN", "BATHYNOMOS", "BATHYN TEST GAME"
    );
    put(&mut image, 0, header.as_bytes());
    // What the console starts goes to the program.
    put(
        &mut image,
        0x300,
        &[0x01, 0xD0, 0x2B, 0x40, 0x09, 0, 0x09, 0],
    );
    put(&mut image, 0x308, &0x8C01_0000_u32.to_le_bytes());

    let folder = record(b"\0", FOLDER, SECTOR as u32);
    let volume = VOLUME as usize * SECTOR;
    put(&mut image, volume, b"\x01CD001\x01");
    put(&mut image, volume + 8, &[b' '; 64]);
    put(&mut image, volume + 80, &both((size / SECTOR) as u32));
    put(&mut image, volume + 120, &[1, 0, 0, 1, 1, 0, 0, 1]);
    put(&mut image, volume + 128, &[0, 8, 8, 0]);
    put(&mut image, volume + 156, &folder);
    put(&mut image, volume + SECTOR, b"\xFFCD001\x01");
    let entries = [
        folder,
        record(b"\x01", FOLDER, SECTOR as u32),
        record(PROGRAM_NAME, PROGRAM, program.len() as u32),
    ];
    put(&mut image, FOLDER as usize * SECTOR, &entries.concat());
    put(&mut image, PROGRAM as usize * SECTOR, program);
    image
}

/// The disc in a CHD file: a track for computers and one of music, both empty, then the game's,
/// which starts where the drive reads at high density.
pub fn chd(region: Region, number: u8, program: &[u8]) -> Vec<u8> {
    const HEADER: usize = 124;
    /// A sector with all that a drive reads of it.
    const UNIT: usize = 2352 + 96;
    const HUNK: usize = 8 * UNIT;
    /// The sectors of the first two tracks.
    const SHORT: usize = 4;

    let image = image(region, number, program);
    let mut sectors = vec![0; 2 * SHORT * UNIT];
    for sector in image.as_chunks::<SECTOR>().0 {
        sectors.extend(sector);
        sectors.resize(sectors.len().next_multiple_of(UNIT), 0);
    }
    sectors.resize(sectors.len().next_multiple_of(HUNK), 0);

    let track = |number: u32, kind: &str, frames: usize, gap: usize| {
        format!(
            "TRACK:{number} TYPE:{kind} SUBTYPE:NONE FRAMES:{frames} PAD:0 PREGAP:{gap} \
             PGTYPE:MODE1 PGSUB:NONE POSTGAP:0\0"
        )
    };
    let tracks = [
        track(1, "MODE1", SHORT, 0),
        track(2, "AUDIO", SHORT, 0),
        track(3, "MODE1", image.len() / SECTOR, START as usize - 2 * SHORT),
    ];
    let hunks = sectors.len() / HUNK;
    let descriptions = HEADER + 4 * hunks;
    let described: usize = tracks.iter().map(|track| 16 + track.len()).sum();
    let data = (descriptions + described).next_multiple_of(HUNK);

    let mut file = b"MComprHD".to_vec();
    let word = |file: &mut Vec<u8>, word: usize| file.extend((word as u32).to_be_bytes());
    word(&mut file, HEADER);
    word(&mut file, 5);
    file.extend([0; 16]); // not compressed
    for size in [sectors.len(), HEADER, descriptions] {
        file.extend((size as u64).to_be_bytes());
    }
    word(&mut file, HUNK);
    word(&mut file, UNIT);
    file.resize(HEADER, 0);
    for hunk in 0..hunks {
        word(&mut file, data / HUNK + hunk);
    }
    for (index, track) in tracks.iter().enumerate() {
        let end = file.len() + 16 + track.len();
        let next = if index + 1 < tracks.len() { end } else { 0 };
        file.extend(b"CHGD");
        word(&mut file, track.len());
        file.extend((next as u64).to_be_bytes());
        file.extend(track.as_bytes());
    }
    file.resize(data, 0);
    file.extend(sectors);
    file
}
