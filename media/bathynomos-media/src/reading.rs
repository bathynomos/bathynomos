//! Books and comics, as titles.

use bathynomos_reader_core::naming::{Kind, Name};
use bathynomos_reader_core::shelf::{Book, Details, Series};

use crate::page::{Heading, Layout, Section};
use crate::title::{Id, Medium, Number, Pictures, Reached, Title};

impl From<&Series> for Title {
    fn from(series: &Series) -> Self {
        Self {
            id: Id::BookSeries(series.key.clone()),
            part_of: None,
            medium: Medium::Books,
            name: series.title.clone(),
            number: None,
            by: series.authors.join(", "),
            length: None,
            added: series.added,
            reached: None,
            pictures: Pictures::default(),
        }
    }
}

/// The book to go on with in a series: under way, or the one that follows.
impl From<&Book> for Title {
    fn from(book: &Book) -> Self {
        let Name {
            kind,
            number,
            title,
        } = &book.name;
        let progress = &book.progress;
        let share = if progress.is_started() && book.pages > 0 {
            (progress.page as f64 / book.pages as f64).min(1.0)
        } else {
            0.0
        };
        Self {
            id: Id::Book(book.key.clone()),
            part_of: Some(Id::BookSeries(book.series.clone())),
            medium: Medium::Books,
            name: title.clone(),
            number: match kind {
                Kind::Volume => Some(Number::Volume(number.clone())),
                Kind::Chapter => Some(Number::Chapter(number.clone())),
                Kind::Other => None,
            },
            by: book.series_title.clone(),
            length: None,
            added: None,
            reached: (!progress.finished).then(|| Reached {
                share,
                at: book.last_read(),
            }),
            pictures: Pictures::default(),
        }
    }
}

/// What the page of a series shows under its actions.
impl From<&Details> for Section {
    fn from(details: &Details) -> Self {
        let books = details.books.iter().map(Title::from);
        Self::of_titles(Heading::Parts, Layout::Line, books)
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_reader_core::shelf::{Key, Progress};
    use jiff::Timestamp;

    use super::*;

    fn key(id: &str) -> Key {
        Key {
            shelf: 0,
            id: id.to_owned(),
        }
    }

    fn book(progress: Progress) -> Book {
        Book {
            key: key("book"),
            series: key("series"),
            series_title: "Blake".to_owned(),
            name: Name::volume("3"),
            is_novel: false,
            pages: 40,
            progress,
            mark: None,
            left_here: None,
            series_read: Timestamp::from_second(7).ok(),
        }
    }

    #[test]
    fn a_book_goes_on_from_its_page() {
        let title = Title::from(&book(Progress {
            page: 10,
            at: Timestamp::from_second(9).ok(),
            ..Progress::default()
        }));
        let reached = Reached {
            share: 0.25,
            at: Timestamp::from_second(9).ok(),
        };
        assert_eq!(title.reached, Some(reached));
        assert_eq!(title.page(), &Id::BookSeries(key("series")));
        assert_eq!(title.number, Some(Number::Volume("3".to_owned())));
        assert_eq!((&*title.name, &*title.by), ("", "Blake"));
    }

    #[test]
    fn the_next_volume_waits_since_the_last_one_was_read() {
        let reached = Title::from(&book(Progress::default())).reached;
        let since = Reached {
            share: 0.0,
            at: Timestamp::from_second(7).ok(),
        };
        assert_eq!(reached, Some(since));
    }

    #[test]
    fn nothing_goes_on_in_a_finished_book() {
        let title = Title::from(&book(Progress {
            finished: true,
            ..Progress::default()
        }));
        assert_eq!(title.reached, None);
    }
}
