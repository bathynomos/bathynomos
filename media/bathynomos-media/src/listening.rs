//! Music, podcasts and the books that are listened to, as titles.

use bathynomos_audio_core::book::{Book, Place};
use bathynomos_audio_core::library::{Album, Kind};
use bathynomos_audio_core::podcasts::Podcast;

use crate::title::{Id, Medium, Reached, Title};

/// An album, a book, or an episode, which are all kept as songs.
impl From<&Album> for Title {
    fn from(album: &Album) -> Self {
        let first = album.songs.first();
        let id = album.id.clone();
        let (id, medium) = match first.map(|song| song.kind).unwrap_or_default() {
            Kind::Music => (Id::Album(id), Medium::Music),
            Kind::Book => (Id::Audiobook(id), Medium::Books),
            Kind::Episode => (Id::PodcastEpisode(id), Medium::Podcasts),
        };
        let name = album.title.as_ref().or(first.map(|song| &song.title));
        Self {
            id,
            part_of: None,
            medium,
            name: name.cloned().unwrap_or_default(),
            by: album.artist.clone().unwrap_or_default(),
            added: album.songs.iter().filter_map(|song| song.added).max(),
            reached: None,
        }
    }
}

/// Dated by its last episode, if it came out since the listener follows it.
impl From<&Podcast> for Title {
    fn from(podcast: &Podcast) -> Self {
        let episodes = podcast.feed.episodes.iter();
        let last = episodes.filter_map(|episode| episode.published).max();
        Self {
            id: Id::Podcast(podcast.id),
            part_of: None,
            medium: Medium::Podcasts,
            name: podcast.feed.title.clone(),
            by: podcast.feed.author.clone().unwrap_or_default(),
            added: last.filter(|last| *last > podcast.followed),
            reached: None,
        }
    }
}

impl Title {
    /// The same, which the listener left at this place of what `book` is made of.
    pub fn left_at(self, book: &Book, place: &Place) -> Self {
        let length = book.length().as_secs_f64();
        let heard = book.heard(place).filter(|_| !place.is_finished);
        let share = heard.map(|heard| {
            if length > 0.0 {
                heard.as_secs_f64() / length
            } else {
                0.0
            }
        });
        Self {
            reached: share.map(|share| Reached {
                share,
                at: Some(place.heard),
            }),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bathynomos_audio_core::library::{Library, Song};
    use jiff::Timestamp;

    use super::*;

    fn song(kind: Kind, id: &str, added: i64) -> Song {
        Song {
            id: id.to_owned(),
            kind,
            title: format!("Part {id}"),
            artist: Some("Ada Morel".to_owned()),
            album: Some("Blake".to_owned()),
            length: Duration::from_secs(100),
            added: Timestamp::from_second(added).ok(),
            ..Song::default()
        }
    }

    fn album(kind: Kind) -> Option<Album> {
        let songs = [song(kind, "1", 5), song(kind, "2", 9)];
        Library::new(songs).albums.pop()
    }

    #[test]
    fn an_album_came_with_its_last_song() {
        let title = album(Kind::Music).as_ref().map(Title::from);
        let expected = Title {
            id: Id::Album("1".to_owned()),
            part_of: None,
            medium: Medium::Music,
            name: "Blake".to_owned(),
            by: "Ada Morel".to_owned(),
            added: Timestamp::from_second(9).ok(),
            reached: None,
        };
        assert_eq!(title, Some(expected));
    }

    #[test]
    fn a_book_that_is_heard_is_among_the_books_and_goes_on_from_its_place() {
        let album = album(Kind::Book);
        let left = |is_finished| {
            let album = album.as_ref()?;
            let place = Place {
                file: "2".to_owned(),
                at: Duration::from_secs(50),
                is_finished,
                heard: Timestamp::UNIX_EPOCH,
            };
            Some(Title::from(album).left_at(&Book::from(album), &place))
        };
        let title = left(false);
        assert_eq!(title.as_ref().map(|it| it.medium), Some(Medium::Books));
        let reached = Reached {
            share: 0.75,
            at: Some(Timestamp::UNIX_EPOCH),
        };
        assert_eq!(title.and_then(|it| it.reached), Some(reached));
        assert_eq!(left(true).and_then(|it| it.reached), None);
    }
}
