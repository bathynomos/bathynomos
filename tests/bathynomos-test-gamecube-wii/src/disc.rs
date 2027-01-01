//! The discs of both consoles, without any file but the game's program.

use aes::cipher::{BlockModeEncrypt as _, KeyIvInit as _, array::Array};

use crate::code::LOADER;
use crate::data::ORIGIN;
use crate::{Region, System, id};

/// Where the loader and the program are on the disc.
const LOADER_AT: usize = 0x2440;
const PROGRAM_AT: usize = 0x3000;

fn put(image: &mut [u8], at: usize, bytes: &[u8]) {
    image[at..][..bytes.len()].copy_from_slice(bytes);
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

/// What the console finds on the disc of the game, or in the partition of a Wii disc.
fn volume(system: System, region: Region, program: &[u8]) -> Vec<u8> {
    let mut image = vec![0; PROGRAM_AT + program.len()];
    put(&mut image, 0, &id(system, region));
    match system {
        System::GameCube => put(&mut image, 0x1C, &words(&[0xC233_9F3D])),
        System::Wii => put(&mut image, 0x18, &words(&[0x5D1C_9EA3])),
    }
    put(&mut image, 0x20, b"BathynomOS games");
    let region = match region {
        Region::America => 1,
        Region::Europe => 2,
    };
    put(&mut image, 0x458, &words(&[region]));

    // Places on a Wii disc are told in words.
    let program_at = match system {
        System::GameCube => PROGRAM_AT,
        System::Wii => PROGRAM_AT / 4,
    };
    let loader = [
        &LOADER[..],
        &[ORIGIN, program.len() as u32, program_at as u32],
    ]
    .concat();
    let header = [0x8120_0000, 4 * loader.len() as u32, 0];
    put(&mut image, LOADER_AT, b"2026/12/25");
    put(&mut image, LOADER_AT + 0x10, &words(&header));
    put(&mut image, LOADER_AT + 0x20, &words(&loader));
    put(&mut image, PROGRAM_AT, program);
    image
}

pub fn gamecube(region: Region, number: u8, program: &[u8]) -> Vec<u8> {
    let mut image = volume(System::GameCube, region, program);
    image[6] = number;
    image
}

/// The key that the partition is encrypted with, and what its ticket has in its place: that
/// key encrypted with the one that all consoles share, which the core knows and this game
/// does without.
const KEY: [u8; 16] = [
    0x87, 0x68, 0xAE, 0x40, 0xAC, 0x0F, 0x56, 0xBF, 0xCC, 0xC6, 0x9C, 0x81, 0x29, 0x59, 0x30, 0xA0,
];
/// It keeps the former name of the system: another text would need another [`KEY`].
const TICKET_KEY: &[u8; 16] = b"Hearth test game";

/// The name of the game to the system. That of [`KEY`] is the same in every region.
pub const TITLE: [u32; 2] = [0x0001_0000, u32::from_be_bytes(*b"RHTE")];

/// A sector of a partition, and how much of it is data, after hashes that are not checked.
const SECTOR: usize = 0x8000;
const HASHES: usize = 0x400;

pub fn wii(region: Region, program: &[u8]) -> Vec<u8> {
    const PARTITION: usize = 0x5_0000;
    const CONTENTS: usize = 0x2C0;
    const DATA: usize = 0x2_0000;

    let volume = volume(System::Wii, region, program);
    let sectors: Vec<u8> = volume.chunks(SECTOR - HASHES).flat_map(sector).collect();

    let mut image = vec![0; PARTITION + DATA];
    put(&mut image, 0, &volume[..0x60]);
    // One partition, of a game.
    put(&mut image, 0x4_0000, &words(&[1, 0x4_0020 / 4]));
    put(&mut image, 0x4_0020, &words(&[PARTITION as u32 / 4, 0]));
    put(&mut image, 0x4_E000, &volume[0x458..0x45C]);

    let partition = &mut image[PARTITION..];
    // Its ticket, whose signature is of the kind of all games.
    let signature = words(&[0x0001_0001]);
    put(partition, 0, &signature);
    put(partition, 0x1BF, TICKET_KEY);
    put(partition, 0x1DC, &words(&TITLE));
    let (contents, data) = (CONTENTS as u32 / 4, DATA as u32 / 4);
    let places = [0x208, contents, 0, 0, 0, data, sectors.len() as u32 / 4];
    put(partition, 0x2A4, &words(&places));

    // What the game needs: a version of the system, and one part, the disc.
    let contents = &mut partition[CONTENTS..];
    put(contents, 0, &signature);
    put(contents, 0x184, &words(&[1, 35, TITLE[0], TITLE[1], 1]));
    put(contents, 0x198, b"01");
    put(contents, 0x1DE, &[0, 1]);

    image.extend(sectors);
    image
}

/// A sector whose hashes are all zeros, which the key of its data starts from.
fn sector(data: &[u8]) -> Vec<u8> {
    let mut sector = vec![0; SECTOR];
    put(&mut sector, HASHES, data);
    let (blocks, _) = Array::slice_as_chunks_mut(&mut sector[HASHES..]);
    cbc::Encryptor::<aes::Aes128>::new(&KEY.into(), &[0; 16].into()).encrypt_blocks(blocks);
    sector
}
