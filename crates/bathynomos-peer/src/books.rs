//! What a device that keeps books tells of them
//! ([ADR 0106](../../../docs/adr/0106-the-app-of-the-home-service-and-its-books.md)).

use std::fs::File;

use bathynomos_save::Digest;
use serde::{Deserialize, Serialize};

use crate::store::StoreResult;

/// Names a book for ever, whatever becomes of its file.
pub type BookId = Digest;

/// The books of a device, which it gives in as many parts as they need.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BookList {
    /// Another one each time that anything told of a book changes. Parts that do not have the
    /// same are not of the same list: whoever puts them together begins again.
    pub version: Digest,
    /// Whole series, in the order in which they are shown.
    pub series: Vec<ListedSeries>,
    /// Where the next part begins, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
}

/// Books that go together, or one that is alone.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListedSeries {
    pub title: String,
    /// Such as "Omnibus".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    pub shelf: BookShelf,
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i16>,
    /// In the order in which they are read.
    pub books: Vec<ListedBook>,
}

/// The kind of books that a series is shown among.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BookShelf {
    Novels,
    Manga,
    Comics,
    /// One that a newer version knows.
    #[serde(other)]
    Unknown,
}

/// A book of a series. What its name does not tell is empty.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListedBook {
    pub id: BookId,
    pub file: BookFile,
    pub format: BookFormat,
    /// Its place in the series, as it is written.
    pub number: String,
    /// Whether the number is that of a chapter, and not of a volume.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_chapter: bool,
    pub title: String,
    /// Whether its pages are known to go from right to left, or not to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_right_to_left: Option<bool>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "what serde calls")]
fn is_false(value: &bool) -> bool {
    !value
}

/// The file of a book, as it is now: another program may complete it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BookFile {
    /// That of its size, of its first 64 KiB and of its last 256 KiB.
    pub digest: Digest,
    pub size: u64,
}

/// What a book is made of.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BookFormat {
    /// A text, laid out by what shows it: an EPUB.
    Text,
    /// A picture for each page: a CBZ or a CBR.
    Pictures,
    Pdf,
    /// One that a newer version knows.
    #[serde(other)]
    Unknown,
}

/// What the list leaves out of a book, for whoever looks at that one.
#[derive(Clone, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub struct BookDetails {
    /// The title that the book gives itself.
    pub title: String,
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i16>,
    pub genres: Vec<String>,
    pub summary: String,
    /// As in `fr` or `en-GB`.
    pub language: String,
}

/// Some bytes of the file of a book: all of it, what is left after a cut, or the page that is
/// read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BookPart {
    /// The digest of [`BookFile`]: a file that changed since is not given in its place.
    pub file: Digest,
    pub offset: u64,
    /// Fewer come at the end of the file.
    pub length: u64,
}

/// The books that a device gives. Its calls block, and may come from several threads at once.
pub trait BookKeeper: Send + Sync {
    /// The part of the list that begins at `from`, without any series when the list is still
    /// `known` and `from` is its beginning. `None` as long as the device could not look at
    /// what it has.
    fn list(&self, known: Option<&Digest>, from: usize) -> StoreResult<Option<BookList>>;

    fn details(&self, book: &BookId) -> StoreResult<Option<BookDetails>>;

    /// The file of this digest, or [`StoreError::Gone`], also for one that changed and was not
    /// looked at again.
    ///
    /// [`StoreError::Gone`]: crate::StoreError::Gone
    fn open(&self, digest: &Digest) -> StoreResult<File>;
}
