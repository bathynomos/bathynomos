//! What the pages know of a title, whatever its medium.

use std::time::Duration;

use bathynomos_reader_core::shelf::Key;
use jiff::Timestamp;

/// In the order of their pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Medium {
    Films,
    Series,
    Music,
    Podcasts,
    /// Those that are listened to among them.
    Books,
}

impl Medium {
    pub const ALL: [Self; 5] = [
        Self::Films,
        Self::Series,
        Self::Music,
        Self::Podcasts,
        Self::Books,
    ];
}

/// What opens a title, in the words of what keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Id {
    Film(String),
    /// Of episodes.
    Series(String),
    /// An episode of a series.
    Episode(String),
    /// A series of books, which may hold a single one.
    BookSeries(Key),
    /// A book of a series.
    Book(Key),
    Album(String),
    Song(String),
    /// By the first of its files.
    Audiobook(String),
    /// By the shelf of its episodes.
    Podcast(String),
    PodcastEpisode(String),
    /// One that the player does not follow, by the address of its feed.
    FoundPodcast(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    pub id: Id,
    /// That of what it is a part of, which has a page.
    pub part_of: Option<Id>,
    pub medium: Medium,
    /// Its own; empty when it only has a number.
    pub name: String,
    pub number: Option<Number>,
    /// Who made it, or what it is a part of; empty when nothing tells.
    pub by: String,
    /// Of what is played.
    pub length: Option<Duration>,
    /// When it came, or the last of its parts.
    pub added: Option<Timestamp>,
    /// `None` when there is nothing to go on with.
    pub reached: Option<Reached>,
    pub pictures: Pictures,
}

/// The pictures of a title, by what names a version of each and changes with it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pictures {
    /// Empty when nothing tells whether there is one.
    pub cover: String,
    pub scene: Option<String>,
    pub logo: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Picture {
    Cover,
    /// A wide one, such as a moment of a film.
    Scene,
    /// The name of the title, as its makers draw it.
    Logo,
}

/// What a part is called among the others. Each language has its own word for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Number {
    Volume(String),
    Chapter(String),
    Episode {
        /// `None` for one that is apart from the seasons.
        season: Option<u32>,
        number: u32,
    },
}

/// Where the player is in a title.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reached {
    /// From 0 to 1: 0 for what comes after a part that is finished.
    pub share: f64,
    pub at: Option<Timestamp>,
}

impl Title {
    /// What has the page of this title: itself, or what it is a part of.
    pub fn page(&self) -> &Id {
        self.part_of.as_ref().unwrap_or(&self.id)
    }
}
