//! Books made of pictures: a CBZ or a CBR, which are ZIP and RAR archives, with a file among
//! the pictures that tells about them.

use std::io::{self, Read, Seek, Write};
use std::path::Path;

use rar_reader::{Archive, Limits, Unsupported};
use zip::ZipArchive;

use crate::about::{About, Error, Kind, Result, Tell, whole};
use crate::{comic, has_extension};

const PICTURES: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];
/// What tells about the book.
const ABOUT: &str = "comicinfo.xml";
/// More than it ever takes, in bytes: an archive may tell any size.
const LARGEST: u64 = 8 << 20;
/// The most memory that unpacking a RAR takes, in bytes.
const MEMORY: u64 = 128 << 20;

/// Whether these files make a book, and the name of the one that tells about it.
fn examine<'a>(names: impl Iterator<Item = &'a str>) -> Result<Option<&'a str>> {
    let mut has_pictures = false;
    let mut about = None;
    for name in names {
        let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
        has_pictures |= has_extension(Path::new(last), &PICTURES);
        if about.is_none() && last.eq_ignore_ascii_case(ABOUT) {
            about = Some(name);
        }
    }
    has_pictures.then_some(about).ok_or(Error::NotABook)
}

pub(crate) fn in_zip<R: Read + Seek>(files: &mut ZipArchive<R>) -> Result<About> {
    let names: Vec<String> = files
        .file_names()
        .flatten()
        .map(|name| name.into_owned())
        .collect();
    let Some(name) = examine(names.iter().map(String::as_str))? else {
        return Ok(About::nothing(Kind::Pictures));
    };
    told(whole(files, name, LARGEST))
}

/// What the file that tells about the book says. The pictures are read without it, so a
/// damaged one says nothing.
fn told(content: Result<Vec<u8>>) -> Result<About> {
    match content {
        Ok(content) => Ok(comic::read(&content)),
        Err(Error::File(error)) => Err(Error::File(error)),
        Err(_) => Ok(About::nothing(Kind::Pictures)),
    }
}

pub(crate) fn in_rar(file: impl Read + Seek, tell: Tell<'_>) -> Result<About> {
    let mut limits = Limits::default();
    limits.max_memory = MEMORY;
    // Those before it are unpacked too when they are compressed together.
    limits.max_total_size = u64::MAX;
    let mut archive = Archive::with_limits(file, limits)?;
    let entries = archive.entries();
    if entries.iter().any(|entry| entry.encrypted) {
        return Err(rar_reader::Error::Unsupported(Unsupported::EncryptedData).into());
    }
    let files = entries.iter().filter(|entry| entry.is_file());
    let Some(name) = examine(files.map(|entry| entry.name.as_str()))? else {
        return Ok(About::nothing(Kind::Pictures));
    };
    let index = entries.iter().position(|entry| entry.name == name);
    let index = index.ok_or(Error::NotABook)?;
    let mut content = Start(Vec::new());
    tell(&About::nothing(Kind::Pictures))?;
    let done = archive.extract(index, &mut content);
    told(done.map(|_| content.0).map_err(Error::from))
}

/// What is unpacked, up to [`LARGEST`].
struct Start(Vec<u8>);

impl Write for Start {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if (self.0.len() + bytes.len()) as u64 > LARGEST {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
