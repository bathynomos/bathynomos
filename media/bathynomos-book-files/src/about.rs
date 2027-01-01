//! What a book tells about itself, whatever its format.

use std::io::{self, BufReader, ErrorKind, Read, Seek};

use rar_reader::Error as RarError;
use serde::{Deserialize, Serialize};
use zip::ZipArchive;
use zip::result::ZipError;

use crate::{epub, pictures};

const ZIP: &[u8] = b"PK";
const RAR: &[u8] = b"Rar!\x1a\x07";
/// Something else may come before it, in the first bytes.
const PDF: &[u8] = b"%PDF-";
const START: u64 = 1024;

/// The most characters that are kept of a name and of a summary, and the most names of a list.
const LONGEST_NAME: usize = 500;
const LONGEST_SUMMARY: usize = 20_000;
const MOST_NAMES: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the file cannot be read: {0}")]
    File(io::Error),
    #[error("it is not a book")]
    NotABook,
    /// Encrypted, or compressed in a way that is not read.
    #[error("the book cannot be opened: {0}")]
    Closed(String),
    #[error("the book is damaged: {0}")]
    Damaged(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            // What unpacks a file says so of one that is damaged, or packed as no book is.
            ErrorKind::InvalidData
            | ErrorKind::InvalidInput
            | ErrorKind::UnexpectedEof
            | ErrorKind::Unsupported => Self::Damaged(error.to_string()),
            _ => Self::File(error),
        }
    }
}

impl From<ZipError> for Error {
    fn from(error: ZipError) -> Self {
        match error {
            ZipError::Io(error) => error.into(),
            error => Self::Damaged(error.to_string()),
        }
    }
}

impl From<RarError> for Error {
    fn from(error: RarError) -> Self {
        match error {
            RarError::Io(error) => error.into(),
            // A book in several files is of a kind that is not read either.
            RarError::Unsupported(_)
            | RarError::Limit(_)
            | RarError::MissingVolume(_)
            | RarError::NotFirstVolume => Self::Closed(error.to_string()),
            error => Self::Damaged(error.to_string()),
        }
    }
}

/// What a book is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A text, laid out by what shows it: an EPUB.
    Text,
    /// A picture for each page: a CBZ or a CBR.
    Pictures,
    /// Pages that a program draws: a PDF.
    Pdf,
}

/// The way its pages are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    LeftToRight,
    RightToLeft,
}

/// What a book tells about itself. Nothing is made up: what it leaves out is empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub kind: Kind,
    pub title: String,
    pub series: String,
    /// Its place in the series, as it is written.
    pub number: String,
    pub authors: Vec<String>,
    pub year: Option<i16>,
    pub genres: Vec<String>,
    pub summary: String,
    /// As in `fr` or `en-GB`.
    pub language: String,
    pub direction: Option<Direction>,
}

impl About {
    /// That of a book that tells nothing.
    pub fn nothing(kind: Kind) -> Self {
        Self {
            kind,
            title: String::new(),
            series: String::new(),
            number: String::new(),
            authors: Vec::new(),
            year: None,
            genres: Vec::new(),
            summary: String::new(),
            language: String::new(),
            direction: None,
        }
    }

    /// The same book, where what a sheet says of it counts first.
    #[must_use]
    pub fn with(self, sheet: &Self) -> Self {
        let text = |own: String, told: &String| if told.is_empty() { own } else { told.clone() };
        let names = |own: Vec<String>, told: &Vec<String>| {
            if told.is_empty() { own } else { told.clone() }
        };
        // The number of the file may be that in another series.
        let is_same = sheet.series.to_lowercase() == self.series.to_lowercase();
        let (series, number) = if sheet.series.is_empty() || is_same {
            (
                text(self.series, &sheet.series),
                text(self.number, &sheet.number),
            )
        } else {
            (sheet.series.clone(), sheet.number.clone())
        };
        Self {
            kind: self.kind,
            title: text(self.title, &sheet.title),
            series,
            number,
            authors: names(self.authors, &sheet.authors),
            year: sheet.year.or(self.year),
            genres: names(self.genres, &sheet.genres),
            summary: text(self.summary, &sheet.summary),
            language: text(self.language, &sheet.language),
            direction: sheet.direction.or(self.direction),
        }
    }

    /// Cuts what no book needs that long.
    pub(crate) fn cut(mut self) -> Self {
        for names in [&mut self.authors, &mut self.genres] {
            names.truncate(MOST_NAMES);
        }
        let names = [
            &mut self.title,
            &mut self.series,
            &mut self.number,
            &mut self.language,
        ];
        let names = names.into_iter().chain(&mut self.authors);
        for name in names.chain(&mut self.genres) {
            cut(name, LONGEST_NAME);
        }
        cut(&mut self.summary, LONGEST_SUMMARY);
        self
    }
}

fn cut(text: &mut String, most: usize) {
    if let Some((end, _)) = text.char_indices().nth(most) {
        text.truncate(end);
    }
}

/// Reads what the book in `file` tells about itself, by its content alone. What a PDF tells is
/// about the program that made it more often than about the book, so it is left out.
pub fn read(file: impl Read + Seek) -> Result<About> {
    read_telling(file, &mut |_| Ok(()))
}

/// The same. What is known at first is given to `tell` where the rest may take long.
pub(crate) fn read_telling(file: impl Read + Seek, tell: Tell<'_>) -> Result<About> {
    Ok(read_whole(file, tell)?.cut())
}

pub(crate) type Tell<'a> = &'a mut dyn FnMut(&About) -> Result<()>;

fn read_whole(file: impl Read + Seek, tell: Tell<'_>) -> Result<About> {
    let mut file = BufReader::new(file);
    match format(&mut file)? {
        Format::Rar => pictures::in_rar(file, tell),
        Format::Zip => {
            let mut files = ZipArchive::new(file)?;
            if epub::is_one(&files) {
                epub::read(&mut files)
            } else {
                pictures::in_zip(&mut files)
            }
        }
        Format::Pdf => Ok(About::nothing(Kind::Pdf)),
    }
}

/// What the file of a book is made as, whatever it is called.
pub(crate) enum Format {
    Rar,
    Zip,
    Pdf,
}

/// The format of `file`, which is left at its start.
pub(crate) fn format(file: &mut (impl Read + Seek)) -> Result<Format> {
    let mut start = Vec::new();
    file.by_ref().take(START).read_to_end(&mut start)?;
    file.rewind()?;
    if start.starts_with(RAR) {
        Ok(Format::Rar)
    } else if start.starts_with(ZIP) {
        Ok(Format::Zip)
    } else if start.windows(PDF.len()).any(|part| part == PDF) {
        Ok(Format::Pdf)
    } else {
        Err(Error::NotABook)
    }
}

/// Adds a name that is not there yet.
pub(crate) fn add(into: &mut Vec<String>, name: &str) {
    if !name.is_empty() && !into.iter().any(|known| known == name) {
        into.push(name.to_owned());
    }
}

/// The year that is written so, if books were made then.
pub(crate) fn year(text: &str) -> Option<i16> {
    let year = text.parse().ok();
    year.filter(|year| (1450..2200).contains(year))
}

/// The text of a file, which may be in UTF-16 too.
pub(crate) fn text(content: &[u8]) -> String {
    let wide = |units: &[u8], read: fn([u8; 2]) -> u16| {
        let (units, _) = units.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|unit| read(*unit)).collect();
        String::from_utf16_lossy(&units)
    };
    match content {
        [0xFF, 0xFE, text @ ..] => wide(text, u16::from_le_bytes),
        [0xFE, 0xFF, text @ ..] => wide(text, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, text @ ..] | text => String::from_utf8_lossy(text).into_owned(),
    }
}

/// Reads a file of an archive, unless it is longer than `most`.
pub(crate) fn whole<R: Read + Seek>(
    files: &mut ZipArchive<R>,
    name: &str,
    most: u64,
) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    let file = files.by_name(name)?;
    if file.take(most + 1).read_to_end(&mut content)? as u64 > most {
        return Err(Error::Damaged(format!("{name} is too long")));
    }
    Ok(content)
}
