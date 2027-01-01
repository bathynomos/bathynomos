//! What the other devices are told of the books.

use std::fs::File;
use std::io;

use bathynomos_book_files::{Direction, Kind, Series, Shelf, Volume, naming};
use bathynomos_peer::{
    BookCover, BookDetails, BookFile, BookFormat, BookId, BookKeeper, BookList, BookShelf,
    ListedBook, ListedSeries, Moved, PlaceList, PlaceMove, PublicKey, StoreError, StoreResult,
};
use bathynomos_save::Digest;

use super::{Book, Books, kept};
use crate::database::Error;
use crate::named::{self, Stamp};
use crate::shared::readers;

/// Bytes of the JSON of a part of the list, but for its last series.
pub(super) const PART: usize = 1 << 20;

impl BookKeeper for Books {
    fn list(&self, known: Option<&Digest>, from: usize) -> StoreResult<Option<BookList>> {
        let list = self.list();
        if let Some(why) = list.refused.filter(|_| list.books.is_empty()) {
            return Err(StoreError::Other(why.to_string()));
        }
        let Some(version) = list.version else {
            return Ok(None);
        };
        let mut part = BookList {
            version,
            series: Vec::new(),
            next: None,
        };
        if from == 0 && known == Some(&version) {
            return Ok(Some(part));
        }
        let mut size = 0;
        for (place, series) in list.series.iter().enumerate().skip(from) {
            if size >= PART {
                part.next = Some(place);
                break;
            }
            let series = listed(series, &list.books);
            size += json(&series)?.len();
            part.series.push(series);
        }
        Ok(Some(part))
    }

    fn details(&self, book: &BookId) -> StoreResult<Option<BookDetails>> {
        let books = self.list().books;
        Ok(books.iter().find(|it| it.id == *book).map(details))
    }

    fn open(&self, digest: &Digest) -> StoreResult<File> {
        let books = self.list().books;
        let files = books.iter().flat_map(|book| &book.files);
        for found in files.filter(|file| file.digest == *digest) {
            let Ok(file) = named::open(&self.directory, &found.path) else {
                continue;
            };
            if Stamp::of(&file.metadata()?) == found.stamp {
                return Ok(file);
            }
        }
        Err(StoreError::Gone)
    }

    fn cover(&self, digest: &Digest) -> StoreResult<BookCover> {
        let books = self.list().books;
        let mut files = books.iter().flat_map(|book| &book.files);
        if !files.any(|file| file.digest == *digest) {
            return Err(StoreError::Gone);
        }
        self.covers.get(digest, || self.open(digest))
    }

    fn places(&self, device: &PublicKey, known: Option<&Digest>) -> StoreResult<Option<PlaceList>> {
        let mut db = self.database.lock();
        let transaction = db.transaction().map_err(Error::from)?;
        let found = readers::places(&transaction, device)?;
        transaction.commit().map_err(Error::from)?;
        let Some((reader, mut places)) = found else {
            return Ok(None);
        };
        let version = Digest::of(&json(&places)?);
        if known == Some(&version) {
            places.clear();
        }
        Ok(Some(PlaceList {
            reader,
            version,
            places,
        }))
    }

    fn move_place(&self, device: &PublicKey, asked: &PlaceMove) -> StoreResult<Option<Moved>> {
        let mut db = self.database.lock();
        let transaction = db.transaction().map_err(Error::from)?;
        let book = kept::book(&transaction, &asked.book).map_err(Error::from)?;
        let book = book.ok_or(StoreError::Gone)?;
        let moved = readers::move_place(&transaction, device, &book, asked)?;
        transaction.commit().map_err(Error::from)?;
        Ok(moved)
    }
}

/// Tells a list from any other whose books or series are told otherwise.
pub(super) fn version(books: &[Book], series: &[Series]) -> io::Result<Digest> {
    let mut told = Vec::new();
    for series in series {
        let listed = json(&listed(series, books))?;
        told.extend_from_slice(Digest::of(&listed).as_bytes());
    }
    for book in books {
        told.extend_from_slice(Digest::of(&json(&details(book))?).as_bytes());
    }
    Ok(Digest::of(&told))
}

fn json(told: &impl serde::Serialize) -> io::Result<Vec<u8>> {
    Ok(serde_json::to_vec(told)?)
}

fn listed(series: &Series, books: &[Book]) -> ListedSeries {
    let heading = &series.heading;
    let volumes = series.books.iter();
    ListedSeries {
        title: heading.title.clone(),
        edition: heading.edition.clone(),
        shelf: match series.shelf {
            Shelf::Novels => BookShelf::Novels,
            Shelf::Manga => BookShelf::Manga,
            Shelf::Comics => BookShelf::Comics,
        },
        authors: heading.authors.clone(),
        year: heading.year,
        books: volumes
            .filter_map(|volume| book(volume, books.get(volume.index)?))
            .collect(),
    }
}

fn book(volume: &Volume, book: &Book) -> Option<ListedBook> {
    let file = book.files.first()?;
    let name = &volume.name;
    Some(ListedBook {
        id: book.id,
        file: BookFile {
            digest: file.digest,
            size: file.stamp.size,
        },
        format: match book.about.kind {
            Kind::Text => BookFormat::Text,
            Kind::Pictures => BookFormat::Pictures,
            Kind::Pdf => BookFormat::Pdf,
        },
        number: name.number.clone(),
        is_chapter: name.kind == naming::Kind::Chapter,
        title: name.title.clone(),
        is_right_to_left: book.about.direction.map(|it| it == Direction::RightToLeft),
    })
}

fn details(book: &Book) -> BookDetails {
    let about = &book.about;
    BookDetails {
        title: about.title.clone(),
        authors: about.authors.clone(),
        year: about.year,
        genres: about.genres.clone(),
        summary: about.summary.clone(),
        language: about.language.clone(),
    }
}
