//! Books made of pictures: a CBZ or a CBR, which are ZIP and RAR archives, with a file among
//! the pictures that tells about them.

use std::io::{self, Read, Seek, Write};
use std::path::Path;

use rar_reader::{Archive, Limits, Unsupported};
use zip::ZipArchive;

use crate::about::{About, Error, Kind, Result, Tell, whole};
#[cfg(feature = "confined")]
use crate::naming;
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

fn names_in_zip<R: Read + Seek>(files: &ZipArchive<R>) -> Vec<String> {
    let names = files.file_names().flatten();
    names.map(|name| name.into_owned()).collect()
}

pub(crate) fn in_zip<R: Read + Seek>(files: &mut ZipArchive<R>) -> Result<About> {
    let names = names_in_zip(files);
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
    let mut archive = open_rar(file)?;
    let Some(name) = examine(names_in_rar(&archive))? else {
        return Ok(About::nothing(Kind::Pictures));
    };
    let name = name.to_owned();
    tell(&About::nothing(Kind::Pictures))?;
    told(unpack(&mut archive, &name, LARGEST))
}

fn open_rar<R: Read + Seek>(file: R) -> Result<Archive<R>> {
    let mut limits = Limits::default();
    limits.max_memory = MEMORY;
    // Those before it are unpacked too when they are compressed together.
    limits.max_total_size = u64::MAX;
    let archive = Archive::with_limits(file, limits)?;
    if archive.entries().iter().any(|entry| entry.encrypted) {
        return Err(rar_reader::Error::Unsupported(Unsupported::EncryptedData).into());
    }
    Ok(archive)
}

fn names_in_rar<R: Read + Seek>(archive: &Archive<R>) -> impl Iterator<Item = &str> {
    let files = archive.entries().iter().filter(|entry| entry.is_file());
    files.map(|entry| entry.name.as_str())
}

/// Unpacks a file of the archive, unless it is longer than `most`.
fn unpack<R: Read + Seek>(archive: &mut Archive<R>, name: &str, most: u64) -> Result<Vec<u8>> {
    let mut entries = archive.entries().iter();
    let index = entries.position(|entry| entry.name == name);
    let index = index.ok_or(Error::NotABook)?;
    let mut content = Start {
        content: Vec::new(),
        most,
    };
    archive.extract(index, &mut content)?;
    Ok(content.content)
}

/// The name of the first page, in the order in which pages are read.
#[cfg(feature = "confined")]
fn first<'a>(names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    // Systems put files of their own beside those of a book.
    let is_hidden = |part: &str| part.starts_with('.') || part == "__MACOSX";
    names
        .filter(|name| {
            // A directory of a ZIP ends so.
            !name.ends_with('/')
                && has_extension(Path::new(name), &PICTURES)
                && !name.split(['/', '\\']).any(is_hidden)
        })
        .min_by(|a, b| naming::order(a, b).then_with(|| a.cmp(b)))
}

#[cfg(feature = "confined")]
pub(crate) fn first_in_zip<R: Read + Seek>(files: &ZipArchive<R>) -> Option<String> {
    first(names_in_zip(files).iter().map(String::as_str)).map(str::to_owned)
}

/// The first page, unless it is longer than `most` bytes.
#[cfg(feature = "confined")]
pub(crate) fn first_in_rar(file: impl Read + Seek, most: u64) -> Result<Option<Vec<u8>>> {
    let mut archive = open_rar(file)?;
    let Some(name) = first(names_in_rar(&archive)).map(str::to_owned) else {
        return Ok(None);
    };
    unpack(&mut archive, &name, most).map(Some)
}

/// What is unpacked, up to a number of bytes.
struct Start {
    content: Vec<u8>,
    most: u64,
}

impl Write for Start {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if (self.content.len() + bytes.len()) as u64 > self.most {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.content.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
