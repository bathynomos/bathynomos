//! What is written beside a book about it, by a program that keeps libraries: an OPF, as Calibre
//! does, or a `ComicInfo.xml` under the name of the book.

use std::io::Read;
use std::path::{Path, PathBuf};

use quick_xml::events::Event;

use crate::about::{About, Error, Result, text};
use crate::xml::Events;
use crate::{comic, epub};

/// More than a sheet ever takes, in bytes. Calibre may put notes and comments in one.
const LARGEST: u64 = 8 << 20;

/// The sheet of the only book of a directory, as Calibre calls it.
const OF_THE_DIRECTORY: &str = "metadata.opf";

/// The extensions of sheets, as the programs that write them do.
const EXTENSIONS: [&str; 2] = ["opf", "xml"];

/// Whether a file with this name may be a sheet.
pub fn is_sheet(file: &Path) -> bool {
    let extension = file.extension().and_then(|it| it.to_str());
    extension.is_some_and(|it| EXTENSIONS.contains(&it))
}

/// Where the sheet of a book may be, the most exact first. `is_only` tells that its directory
/// has no other book.
pub fn sheets_of(book: &Path, is_only: bool) -> impl Iterator<Item = PathBuf> {
    let named = EXTENSIONS.map(|extension| book.with_extension(extension));
    let of_all = is_only.then(|| book.with_file_name(OF_THE_DIRECTORY));
    named.into_iter().chain(of_all)
}

/// Reads what a sheet says of its book, whose kind it does not tell for sure.
pub fn read_sheet(file: impl Read) -> Result<About> {
    let mut content = Vec::new();
    if file.take(LARGEST + 1).read_to_end(&mut content)? as u64 > LARGEST {
        return Err(Error::Damaged("it is too long".to_owned()));
    }
    let xml = text(&content);
    let root = Events::of(&xml).find_map(|event| match event {
        Event::Start(tag) => Some(tag.local_name().as_ref().to_owned()),
        _ => None,
    });
    let about = match root.as_deref() {
        Some("package") => epub::package_about(&xml),
        Some("ComicInfo") => comic::read(&content),
        _ => return Err(Error::NotABook),
    };
    Ok(about.cut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_read_by_what_it_holds() -> Result<()> {
        let opf = r#"<?xml version="1.0"?><package xmlns:dc="dc"><metadata>
            <dc:title>Sails</dc:title><dc:creator>Morel, Ada</dc:creator>
            <meta name="calibre:series" content="Boats"/>
            <meta name="calibre:series_index" content="2.0"/></metadata></package>"#;
        let about = read_sheet(opf.as_bytes())?;
        let told = (&*about.title, &*about.series, &*about.number);
        assert_eq!(told, ("Sails", "Boats", "2"));
        assert_eq!(about.authors, ["Ada Morel"]);

        // Midnight of 1 January in Paris, and nobody.
        let opf = r"<package><metadata><date>2009-12-31T23:00:00+00:00</date>
            <creator>Unknown</creator></metadata></package>";
        let about = read_sheet(opf.as_bytes())?;
        assert_eq!((about.year, about.authors.len()), (Some(2010), 0));

        let about = read_sheet(&b"<ComicInfo><Series>Blake</Series></ComicInfo>"[..])?;
        assert_eq!(about.series, "Blake");
        for other in ["<html><title>Sails</title></html>", "Sails", ""] {
            assert!(matches!(read_sheet(other.as_bytes()), Err(Error::NotABook)));
        }
        Ok(())
    }

    #[test]
    fn a_sheet_counts_before_the_book_and_leaves_the_rest() -> Result<()> {
        let book = "<ComicInfo><Title>x</Title><Series>Other</Series><Number>7</Number>\
            <Writer>Bo Lin</Writer></ComicInfo>";
        let book = read_sheet(book.as_bytes())?;
        let sheet =
            read_sheet(&b"<ComicInfo><Title>Dawn</Title><Series>Blake</Series></ComicInfo>"[..])?;
        let about = book.clone().with(&sheet);
        let told = (&*about.title, &*about.series, &*about.number);
        assert_eq!(told, ("Dawn", "Blake", ""));
        assert_eq!(about.authors, ["Bo Lin"]);

        let same = read_sheet(&b"<ComicInfo><Series>other</Series></ComicInfo>"[..])?;
        assert_eq!(book.with(&same).number, "7");
        Ok(())
    }
}
