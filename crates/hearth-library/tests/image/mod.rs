//! Disc images that the tests write.

use std::io::Write as _;

use zip::ZipWriter;
use zip::write::SimpleFileOptions;

pub mod iso;

pub use iso::{SECTOR, iso, playstation};

pub const RAW_SECTOR: usize = 2352;

/// The sectors of an image as a drive reads them from a CD in `mode`.
pub fn raw(image: &[u8], mode: u8) -> Vec<u8> {
    let sectors = image.chunks_exact(SECTOR).map(|data| {
        let mut sector = vec![0; 15];
        sector.push(mode);
        sector.resize(if mode == 2 { 24 } else { 16 }, 0);
        sector.extend(data);
        sector.resize(RAW_SECTOR, 0);
        sector
    });
    sectors.flatten().collect()
}

/// A CHD file whose sectors, stored as they are, take `unit` bytes each.
pub fn chd(sectors: &[u8], unit: usize, tag: &[u8; 4], description: &str) -> Vec<u8> {
    const HEADER: usize = 124;
    const UNITS: usize = 4;
    let hunk = UNITS * unit;
    let mut sectors = sectors.to_vec();
    sectors.resize(sectors.len().next_multiple_of(hunk), 0);
    let hunks = sectors.len() / hunk;
    let map = HEADER;
    let metadata = map + 4 * hunks;
    // The offsets of hunks are in hunks.
    let data = (metadata + 16 + description.len() + 1).next_multiple_of(hunk);

    let mut file = b"MComprHD".to_vec();
    file.extend((HEADER as u32).to_be_bytes());
    file.extend(5_u32.to_be_bytes());
    file.extend([0; 16]); // not compressed
    for size in [sectors.len(), map, metadata] {
        file.extend((size as u64).to_be_bytes());
    }
    for size in [hunk, unit] {
        file.extend((size as u32).to_be_bytes());
    }
    file.resize(HEADER, 0);
    for index in 0..hunks {
        file.extend(((data / hunk + index) as u32).to_be_bytes());
    }
    file.extend(tag);
    file.extend((description.len() as u32 + 1).to_be_bytes());
    file.extend([0; 8]); // the last of its kind
    file.extend(description.as_bytes());
    file.resize(data, 0);
    file.extend(sectors);
    file
}

/// The sectors of a CD as CHD files have them, each with the 96 bytes of its subchannels.
fn with_subchannels(sectors: &[u8], size: usize) -> Vec<u8> {
    let padded = sectors.chunks_exact(size).map(|sector| {
        let mut unit = sector.to_vec();
        unit.resize(RAW_SECTOR + 96, 0);
        unit
    });
    padded.flatten().collect()
}

pub fn cd_chd(sectors: &[u8], size: usize, description: &str) -> Vec<u8> {
    chd(
        &with_subchannels(sectors, size),
        RAW_SECTOR + 96,
        b"CHT2",
        description,
    )
}

pub const TRACK: &str = "TRACK:1 TYPE:MODE2_RAW SUBTYPE:NONE FRAMES:19 PREGAP:0 PGTYPE:MODE1 PGSUB:RW \
                     POSTGAP:0";

pub fn zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default())?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}
