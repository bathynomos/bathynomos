//! Reading the titles of the Nintendo 3DS: which game each is or is for, and whether its
//! console's keys still protect it.
//!
//! A program or its data is an NCCH: a signature of 0x100 bytes, the magic `NCCH`, then a
//! header that is never encrypted and whose flags state whether the rest is. A cartridge
//! image is an NCSD, a table of up to eight of them of which the first is the game. A
//! homebrew program (`3DSX`) is never encrypted.
//!
//! A title to install, a game, an update or an add-on, is a CIA: a header, then certificates,
//! a ticket, the metadata (TMD) that names the title and lists its contents, those contents,
//! each an NCCH, and a last part with its name. The metadata is big-endian, the rest
//! little-endian.
//!
//! BathynomOS holds no console key, so it plays a title only when its owner has decrypted it.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::Path;

use crate::own_names::{OwnNames, text};
use crate::package::{self, PackageError};
use crate::titles::{Beside, GameNumber, Holds, Kind, Label, Title};

const HEADER: usize = 0x200;
/// Unit of the offsets of an NCSD partition table, in bytes.
const MEDIA_UNIT: u64 = 0x200;
/// Offsets in both headers.
const MAGIC: usize = 0x100;
/// Offset of the first partition in the partition table of an NCSD.
const FIRST_PARTITION: usize = 0x120;
/// Offset of the number of the title of an NCCH.
const PROGRAM_ID: usize = 0x118;
/// Offset of the byte of the NCCH flags that describes its encryption.
const CRYPTO_FLAGS: usize = 0x18f;
const NO_CRYPTO: u8 = 1 << 2;
/// Furthest that a file is read to tell what it is: cartridge images hold their game at
/// 0x4000, and one inside an archive is decompressed up to there.
const READ_LIMIT: u64 = 1024 * 1024;

/// The header of a CIA, and the bits in it that say which contents it has.
const CIA_HEADER: u32 = 0x2020;
const CIA_CONTENTS: Range<usize> = 0x20..0x2020;
/// What each part of a CIA is aligned to.
const CIA_ALIGNMENT: u64 = 0x40;

/// In the ticket, after its signature: a list that starts with a word, then its own length.
const TICKET_LIST: usize = 0x164;

/// Offsets in the metadata, after its signature.
const TMD_TITLE: usize = 0x4c;
const TMD_VERSION: usize = 0x9c;
const TMD_COUNT: usize = 0x9e;
/// Where its list of contents starts, and the length of one.
const TMD_CONTENTS: usize = 0x9c4;
const TMD_CONTENT: usize = 0x30;
/// In the type of a content: its title's key encrypts it.
const CONTENT_ENCRYPTED: u16 = 1;

/// What the high half of the number of a title says that it is.
const GAME: u64 = 0x0004_0000;
const UPDATE: u64 = 0x0004_000e;
const ADD_ON: u64 = 0x0004_008c;

/// In the last part of a CIA, the icon and names of the title (SMDH), and in these the names,
/// one for each language.
const META_SMDH: u64 = 0x400;
const SMDH_NAMES: usize = 8;
const SMDH_NAME: usize = 0x200;
/// What is read of it: up to the last of them.
const SMDH_SIZE: u64 = (SMDH_NAMES + SMDH_LANGUAGES.len() * SMDH_NAME) as u64;
/// Their languages, in order. The places after them are empty.
const SMDH_LANGUAGES: [&str; 12] = [
    "ja", "en", "fr", "de", "it", "es", "zh-CN", "ko", "nl", "pt", "ru", "zh-TW",
];
/// The long name of the program, after its short one, in UTF-16.
const SMDH_LONG_NAME: Range<usize> = 0x80..0x180;

/// Where the header of an NCCH says that its files (ExeFS) are, in units of [`MEDIA_UNIT`].
const FILES: usize = 0x1a0;
/// Their own header: what each is called, where it starts after this header, and its length.
const FILES_HEADER: u64 = 0x200;
const FILES_COUNT: usize = 10;
const FILE: usize = 0x10;
/// That with the icon and names of the program.
const ICON: [u8; 8] = *b"icon\0\0\0\0";

/// Reads up to so many bytes of a file, from an offset.
pub type ReadAt<'a> = dyn FnMut(u64, u64) -> Result<Vec<u8>, PackageError> + 'a;

/// What the program or cartridge image that `read` reads is, if it is not encrypted.
pub fn of_program(read: &mut ReadAt<'_>) -> Result<Holds, PackageError> {
    let start = header(read, 0)?;
    if start.starts_with(b"3DSX") {
        return Ok(Holds::Game(None));
    }
    if magic(&start) != b"NCSD" {
        return check_title(&start).map(Holds::Game);
    }
    check_title(&header(read, first_partition(&start)?)?).map(Holds::Game)
}

/// Where the game is in a cartridge image that starts with this.
fn first_partition(start: &[u8; HEADER]) -> Result<u64, PackageError> {
    let offset = u64::from(u32::from_le_bytes(array(start, FIRST_PARTITION)?)) * MEDIA_UNIT;
    if !(HEADER as u64..=READ_LIMIT).contains(&offset) {
        return Err(PackageError::Damaged);
    }
    Ok(offset)
}

/// What the CIA of `size` bytes that `read` reads is, if nothing at its start is encrypted.
/// Its name is only read when `is_near`, that is when the end is as near as the start.
pub fn of_cia(read: &mut ReadAt<'_>, size: u64, is_near: bool) -> Result<Holds, PackageError> {
    let cia = Cia::read(read, size)?;
    if cia.is_encrypted {
        return Err(PackageError::Encrypted);
    }
    let first = cia.contents.first().ok_or(PackageError::Damaged)?;
    let number = check_title(&header(read, first.place.start)?)?;
    let kind = match cia.title >> 32 {
        GAME | UPDATE if !first.is_program => return Err(PackageError::Damaged),
        GAME => return Ok(Holds::GameIn(number, first.place.clone())),
        UPDATE => Kind::Update,
        ADD_ON => Kind::AddOn,
        _ => return Err(PackageError::NotRecognised),
    };
    let name = if is_near {
        cia.names(read)?.spoken("en").map(str::to_owned)
    } else {
        None
    };
    Ok(Holds::Title(Title {
        kind,
        game: game_number(cia.title),
        file: format!("{:016x}.cia", cia.title),
        version: cia.version,
        shown_version: shown_version(cia.version),
        contents: cia.contents.iter().map(|content| content.index).collect(),
        name,
    }))
}

/// The update or add-on in the file at `path`, no content of which is encrypted.
pub fn whole_title(path: &Path) -> Result<Title, PackageError> {
    let file = File::open(path).map_err(package::from_io)?;
    let size = file.metadata().map_err(package::from_io)?.len();
    let mut read = read_file(&file);
    let Holds::Title(title) = of_cia(&mut read, size, false)? else {
        return Err(PackageError::NotRecognised);
    };
    for content in Cia::read(&mut read, size)?.contents {
        check_title(&header(&mut read, content.place.start)?)?;
    }
    Ok(title)
}

/// The number of the game in the file at `path`.
pub fn number_of(path: &Path) -> Result<Option<GameNumber>, PackageError> {
    let file = File::open(path).map_err(package::from_io)?;
    match of_program(&mut read_file(&file))? {
        Holds::Game(number) => Ok(number),
        Holds::GameIn(..) | Holds::Title(_) => Ok(None),
    }
}

/// What the file at `path` says of itself, whether or not its contents are encrypted. `None`
/// when it is no game of this console, nor what goes with one.
pub fn label(path: &Path) -> Result<Option<Label>, PackageError> {
    let file = File::open(path).map_err(package::from_io)?;
    let size = file.metadata().map_err(package::from_io)?.len();
    let mut read = read_file(&file);
    let start = header(&mut read, 0)?;
    if u32::from_le_bytes(array(&start, 0)?) == CIA_HEADER {
        return label_of_cia(&mut read, size);
    }
    let program = match magic(&start) {
        b"NCSD" => first_partition(&start)?,
        b"NCCH" => 0,
        _ => return Ok(None),
    };
    let start = header(&mut read, program)?;
    let Some(game) = title_number(&start)? else {
        return Ok(None);
    };
    Ok(Some(Label {
        game,
        beside: None,
        names: names_in_program(&mut read, program, &start)?,
    }))
}

fn label_of_cia(read: &mut ReadAt<'_>, size: u64) -> Result<Option<Label>, PackageError> {
    let cia = Cia::read(read, size)?;
    let kind = match cia.title >> 32 {
        GAME => None,
        UPDATE => Some(Kind::Update),
        ADD_ON => Some(Kind::AddOn),
        _ => return Ok(None),
    };
    let mut names = cia.names(read)?;
    let program = cia.contents.first().filter(|first| first.is_program);
    if let Some(program) = program.filter(|_| names == OwnNames::default() && !cia.is_encrypted) {
        let start = header(read, program.place.start)?;
        names = names_in_program(read, program.place.start, &start)?;
    }
    Ok(Some(Label {
        game: game_number(cia.title),
        beside: kind.map(|kind| Beside {
            kind,
            version: cia.version,
            shown_version: shown_version(cia.version),
        }),
        names,
    }))
}

/// The names in the program at `offset`, which has this header: none when it is encrypted.
fn names_in_program(
    read: &mut ReadAt<'_>,
    offset: u64,
    header: &[u8; HEADER],
) -> Result<OwnNames, PackageError> {
    let files = u64::from(u32::from_le_bytes(array(header, FILES)?)) * MEDIA_UNIT;
    if magic(header) != b"NCCH" || header[CRYPTO_FLAGS] & NO_CRYPTO == 0 || files == 0 {
        return Ok(OwnNames::default());
    }
    let files = offset + files;
    let listed = read(files, (FILES_COUNT * FILE) as u64)?;
    let mut listed = listed.as_chunks::<FILE>().0.iter();
    let Some(icon) = listed.find(|file| file.starts_with(&ICON)) else {
        return Ok(OwnNames::default());
    };
    let icon = files + FILES_HEADER + u64::from(u32::from_le_bytes(array(icon, ICON.len())?));
    names_at(read, icon)
}

/// The names in the SMDH at `offset`, if there is one.
fn names_at(read: &mut ReadAt<'_>, offset: u64) -> Result<OwnNames, PackageError> {
    let smdh = read(offset, SMDH_SIZE)?;
    if !smdh.starts_with(b"SMDH") {
        return Ok(OwnNames::default());
    }
    let names = smdh
        .get(SMDH_NAMES..)
        .ok_or(PackageError::Damaged)?
        .as_chunks::<SMDH_NAME>()
        .0
        .iter()
        .map(|name| text(&name[SMDH_LONG_NAME]));
    Ok(OwnNames::new(SMDH_LANGUAGES.into_iter().zip(names)))
}

/// The version of a title as its console shows it.
fn shown_version(version: u16) -> String {
    format!(
        "{}.{}.{}",
        version >> 10,
        version >> 4 & 0x3f,
        version & 0xf
    )
}

fn read_file(mut file: &File) -> impl FnMut(u64, u64) -> Result<Vec<u8>, PackageError> {
    move |offset, limit| {
        let mut bytes = vec![0; usize::try_from(limit).map_err(|_| PackageError::Damaged)?];
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(package::from_io)?;
        Ok(bytes)
    }
}

/// An update and an add-on have the low half of the number of their game.
fn game_number(title: u64) -> GameNumber {
    GameNumber(title & u64::from(u32::MAX))
}

fn header(read: &mut ReadAt<'_>, offset: u64) -> Result<[u8; HEADER], PackageError> {
    read(offset, HEADER as u64)?
        .try_into()
        .map_err(|_| PackageError::Damaged)
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], PackageError> {
    bytes
        .get(at..)
        .and_then(<[u8]>::first_chunk)
        .copied()
        .ok_or(PackageError::Damaged)
}

fn magic(header: &[u8; HEADER]) -> &[u8] {
    &header[MAGIC..MAGIC + 4]
}

/// The number of the game whose header this is, or `None` for the program of something else,
/// such as a demo, which may share the low half; fails when it is encrypted.
fn check_title(header: &[u8; HEADER]) -> Result<Option<GameNumber>, PackageError> {
    if magic(header) != b"NCCH" {
        return Err(PackageError::NotRecognised);
    }
    if header[CRYPTO_FLAGS] & NO_CRYPTO == 0 {
        return Err(PackageError::Encrypted);
    }
    title_number(header)
}

/// The number in the header of a program, which nothing encrypts.
fn title_number(header: &[u8; HEADER]) -> Result<Option<GameNumber>, PackageError> {
    let number = u64::from_le_bytes(array(header, PROGRAM_ID)?);
    Ok((number >> 32 == GAME).then(|| game_number(number)))
}

/// What follows the signature of a ticket or of the metadata.
fn signed(part: &[u8]) -> Result<&[u8], PackageError> {
    let signature = match u32::from_be_bytes(array(part, 0)?) {
        0x1_0000 | 0x1_0003 => 0x240,
        0x1_0001 | 0x1_0004 => 0x140,
        _ => return Err(PackageError::Damaged),
    };
    part.get(signature..).ok_or(PackageError::Damaged)
}

/// What a CIA says of its title.
struct Cia {
    title: u64,
    version: u16,
    /// Those that it has, in their order.
    contents: Vec<Content>,
    /// Its last part.
    meta: Range<u64>,
    /// Whether its key encrypts some of its contents.
    is_encrypted: bool,
}

struct Content {
    /// Whether it is the program of a game or of an update: the first of the list.
    is_program: bool,
    index: u16,
    place: Range<u64>,
}

impl Cia {
    fn read(read: &mut ReadAt<'_>, size: u64) -> Result<Self, PackageError> {
        let start = read(0, CIA_HEADER.into())?;
        if u32::from_le_bytes(array(&start, 0)?) != CIA_HEADER {
            return Err(PackageError::NotRecognised);
        }
        let present = start.get(CIA_CONTENTS).ok_or(PackageError::Damaged)?;
        let length = |at| Ok::<_, PackageError>(u32::from_le_bytes(array(&start, at)?).into());
        let [certificates, ticket, metadata, meta] =
            [length(8)?, length(12)?, length(16)?, length(20)?];
        let contents_size = u64::from_le_bytes(array(&start, 24)?);

        let after = |place: &Range<u64>, length: u64| {
            let start = place.end.checked_next_multiple_of(CIA_ALIGNMENT);
            let place = start.and_then(|start| Some(start..start.checked_add(length)?));
            place.ok_or(PackageError::Damaged)
        };
        let certificates = after(&(0..CIA_HEADER.into()), certificates)?;
        let ticket = after(&certificates, ticket)?;
        let metadata = after(&ticket, metadata)?;
        let contents_place = after(&metadata, contents_size)?;
        let meta = after(&contents_place, meta)?;
        let end = if meta.is_empty() {
            contents_place.end
        } else {
            meta.end
        };
        let is_meta_whole = meta.is_empty() || meta.end - meta.start >= META_SMDH;
        if metadata.end > READ_LIMIT || end > size || !is_meta_whole {
            return Err(PackageError::Damaged);
        }

        // The engine takes no title without a whole ticket.
        let ticket = read(ticket.start, ticket.end - ticket.start)?;
        let list = signed(&ticket)?
            .get(TICKET_LIST..)
            .ok_or(PackageError::Damaged)?;
        if (list.len() as u64) < u64::from(u32::from_be_bytes(array(list, 4)?)) {
            return Err(PackageError::Damaged);
        }

        let tmd = read(metadata.start, metadata.end - metadata.start)?;
        let body = signed(&tmd)?;
        let count = u16::from_be_bytes(array(body, TMD_COUNT)?);
        let listed = body
            .get(TMD_CONTENTS..)
            .and_then(|list| list.get(..usize::from(count) * TMD_CONTENT))
            .ok_or(PackageError::Damaged)?;
        let mut contents = Vec::new();
        let mut is_encrypted = false;
        let mut end = contents_place.start;
        for (position, content) in listed.as_chunks::<TMD_CONTENT>().0.iter().enumerate() {
            let index = u16::from_be_bytes(array(content, 4)?);
            let bits = present.get(usize::from(index / 8)).copied();
            if bits.unwrap_or_default() & (0x80 >> (index % 8)) == 0 {
                continue;
            }
            is_encrypted |= u16::from_be_bytes(array(content, 6)?) & CONTENT_ENCRYPTED != 0;
            let size = u64::from_be_bytes(array(content, 8)?);
            if size < HEADER as u64 {
                return Err(PackageError::Damaged);
            }
            let place = end..end.checked_add(size).ok_or(PackageError::Damaged)?;
            end = place.end;
            contents.push(Content {
                is_program: (position, index) == (0, 0),
                index,
                place,
            });
        }
        if end > contents_place.end {
            return Err(PackageError::Damaged);
        }
        Ok(Self {
            title: u64::from_be_bytes(array(body, TMD_TITLE)?),
            version: u16::from_be_bytes(array(body, TMD_VERSION)?),
            contents,
            meta,
            is_encrypted,
        })
    }

    /// The names in its last part.
    fn names(&self, read: &mut ReadAt<'_>) -> Result<OwnNames, PackageError> {
        let start = self.meta.start + META_SMDH;
        if start + SMDH_SIZE > self.meta.end {
            return Ok(OwnNames::default());
        }
        names_at(read, start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_file(bytes: &[u8]) -> Result<(), PackageError> {
        let mut read = |at: u64, limit: u64| {
            let rest = bytes.get(at as usize..).unwrap_or_default();
            Ok(rest[..rest.len().min(limit as usize)].to_vec())
        };
        of_program(&mut read).map(|_| ())
    }

    fn title(flags: u8) -> Vec<u8> {
        let mut header = vec![0; HEADER];
        header[MAGIC..MAGIC + 4].copy_from_slice(b"NCCH");
        header[CRYPTO_FLAGS] = flags;
        header
    }

    fn cartridge(partition: u32, title: &[u8]) -> Vec<u8> {
        let mut image = vec![0; HEADER];
        image[MAGIC..MAGIC + 4].copy_from_slice(b"NCSD");
        image[FIRST_PARTITION..FIRST_PARTITION + 4].copy_from_slice(&partition.to_le_bytes());
        image.resize(partition as usize * HEADER, 0);
        image.extend(title);
        image
    }

    #[test]
    fn decrypted_games_and_homebrew_are_accepted() {
        assert_eq!(check_file(&title(NO_CRYPTO)), Ok(()));
        assert_eq!(check_file(&cartridge(0x20, &title(NO_CRYPTO | 2))), Ok(()));
        let mut homebrew = b"3DSX".to_vec();
        homebrew.resize(HEADER, 0);
        assert_eq!(check_file(&homebrew), Ok(()));
    }

    #[test]
    fn encrypted_games_are_refused() {
        for flags in [0, 1, 0x20] {
            let encrypted = Err(PackageError::Encrypted);
            assert_eq!(check_file(&title(flags)), encrypted);
            assert_eq!(check_file(&cartridge(0x20, &title(flags))), encrypted);
        }
    }

    #[test]
    fn a_game_has_the_low_half_of_its_number() {
        let mut title = title(NO_CRYPTO);
        let mut number_of = |number: u64| {
            title[PROGRAM_ID..PROGRAM_ID + 8].copy_from_slice(&number.to_le_bytes());
            let image = cartridge(0x20, &title);
            of_program(&mut |at, limit| {
                let at = at as usize;
                Ok(image[at..at + limit as usize].to_vec())
            })
        };
        let game = Holds::Game(Some(GameNumber(0x0012_3400)));
        assert_eq!(number_of(0x0004_0000_0012_3400), Ok(game));
        let demo = number_of(0x0004_0002_0012_3400);
        assert_eq!(demo, Ok(Holds::Game(None)));
    }

    #[test]
    fn a_program_has_its_names_in_its_icon() -> Result<(), Box<dyn std::error::Error>> {
        let at = |offset: usize| cartridge(0x20, &[]).len() + offset;
        let mut image = cartridge(0x20, &title(NO_CRYPTO));
        let number = 0x0004_0000_0012_3400_u64.to_le_bytes();
        image[at(PROGRAM_ID)..][..8].copy_from_slice(&number);
        image[at(FILES)..][..4].copy_from_slice(&2_u32.to_le_bytes());
        image.resize(at(0x400 + 0x200 + 0x10 + SMDH_SIZE as usize), 0);
        // The second of the files, after another.
        image[at(0x400 + FILE)..][..8].copy_from_slice(&ICON);
        image[at(0x400 + FILE + 8)..][..4].copy_from_slice(&0x10_u32.to_le_bytes());
        let icon = at(0x400 + 0x200 + 0x10);
        image[icon..][..4].copy_from_slice(b"SMDH");
        let name: Vec<_> = "Quête".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let french = icon + SMDH_NAMES + 2 * SMDH_NAME + SMDH_LONG_NAME.start;
        image[french..][..name.len()].copy_from_slice(&name);

        let file = tempfile::NamedTempFile::new()?;
        std::fs::write(file.path(), &image)?;
        let read = label(file.path())?.ok_or("no label")?;
        assert_eq!(read.game, GameNumber(0x0012_3400));
        assert_eq!(read.names.spoken("fr"), Some("Quête"));

        // Its number stays readable when it is encrypted, and its names do not.
        image[at(CRYPTO_FLAGS)] = 0;
        std::fs::write(file.path(), &image)?;
        let read = label(file.path())?.ok_or("no label")?;
        assert_eq!(read.game, GameNumber(0x0012_3400));
        assert_eq!(read.names, OwnNames::default());
        Ok(())
    }

    #[test]
    fn a_version_is_shown_as_its_console_does() {
        assert_eq!(shown_version(1 << 10 | 2 << 4 | 3), "1.2.3");
        assert_eq!(shown_version(u16::MAX), "63.63.15");
    }

    #[test]
    fn malformed_files_are_refused() {
        let image = cartridge(0x20, &title(NO_CRYPTO));
        let damaged = Err(PackageError::Damaged);
        assert_eq!(check_file(&image[..0x100]), damaged);
        assert_eq!(check_file(&image[..0x4100]), damaged);
        for partition in [0u32, u32::MAX] {
            let mut image = image.clone();
            image[FIRST_PARTITION..FIRST_PARTITION + 4].copy_from_slice(&partition.to_le_bytes());
            assert_eq!(check_file(&image), damaged);
        }
        assert_eq!(check_file(&[0; HEADER]), Err(PackageError::NotRecognised));
    }
}
