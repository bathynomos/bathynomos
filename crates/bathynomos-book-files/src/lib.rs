//! The files of books, and what they tell about themselves
//! ([ADR 0106](../../../docs/adr/0106-the-app-of-the-home-service-and-its-books.md)).
//!
//! They are made by strangers, so a service has them read by a process that can do nothing
//! else, with the feature `confined`: `BookReader` starts it, and `read_confined` is what it runs.

mod about;
mod comic;
#[cfg(feature = "confined")]
mod confined;
#[cfg(feature = "confined")]
mod cover;
mod epub;
pub mod naming;
mod pictures;
mod series;
mod sheet;
mod xml;

use std::path::Path;

pub use about::{About, Direction, Error, Kind, Result, read};
#[cfg(feature = "confined")]
pub use confined::{BookReader, Task, Unread, Work, read_confined};
pub use series::{Item, Key, Series, Shelf, Source, Volume, arrange};
pub use sheet::{is_sheet, read_sheet, sheets_of};

/// The extensions of the files that are books, in small letters. What a file is called does
/// not tell its format: many CBR are ZIP files.
const EXTENSIONS: [&str; 6] = ["epub", "cbz", "zip", "cbr", "rar", "pdf"];

/// Whether a file with this name may be a book.
pub fn is_book(file: &Path) -> bool {
    has_extension(file, &EXTENSIONS)
}

fn has_extension(file: &Path, among: &[&str]) -> bool {
    let extension = file.extension().and_then(|it| it.to_str());
    extension.is_some_and(|it| among.iter().any(|one| one.eq_ignore_ascii_case(it)))
}
