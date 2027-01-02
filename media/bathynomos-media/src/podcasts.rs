//! The podcasts that the listener follows.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{io, thread};

use bathynomos_audio_core::book::{Book, File};
use bathynomos_audio_core::directory::{self, Directory};
use bathynomos_audio_core::library::Song;
use bathynomos_audio_core::podcasts::Podcast;
use bathynomos_audio_core::server::feeds::{self, Feeds, Show};
use bathynomos_audio_core::server::{Server, Trouble};
use bathynomos_audio_core::track::Track;
use bathynomos_kit::covers::AccountCovers;
use jiff::Timestamp;
use tracing::warn;

use crate::bookmarks::Bookmarks;
use crate::page::{Heading, Layout, Section};
use crate::songs::Heard;
use crate::source::Source;
use crate::space::{Collection, Told};
use crate::title::{Id, Medium, Picture, Pictures, Title};

/// How often they are read again.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// How soon those whose server was away are, the first time: then twice as late each time.
const AGAIN: Duration = Duration::from_secs(5 * 60);
/// As wide as a cover is ever shown, in pixels.
const WIDEST: u32 = 1440;

pub struct Podcasts {
    feeds: Arc<Feeds>,
    /// What gives the episodes, as it names them.
    server: Arc<dyn Server>,
    bookmarks: Arc<Bookmarks>,
    covers: Option<Arc<AccountCovers>>,
    /// What was found last, by the addresses of the feeds.
    found: Mutex<HashMap<String, Found>>,
    /// Closes with this, and ends the thread that reads them again.
    renewer: Mutex<Option<Sender<Infallible>>>,
}

/// What was looked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The podcast at the address that was typed.
    At(Box<Title>),
    /// Those that the words name, the likeliest first.
    Named(Vec<Title>),
}

/// Why a podcast is not followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotFollowed {
    /// Its feed is not read.
    Absent,
    /// This device does not keep it.
    NotKept,
}

/// A podcast that is not followed.
#[derive(Default)]
struct Found {
    cover: Option<String>,
    /// What its feed tells, once it is read.
    podcast: Option<Podcast>,
}

/// A podcast, and its episodes from the last one.
struct Followed {
    show: Show,
    episodes: Vec<Song>,
}

impl Podcasts {
    pub fn new(
        feeds: Arc<Feeds>,
        bookmarks: Arc<Bookmarks>,
        covers: Option<Arc<AccountCovers>>,
    ) -> Self {
        Self {
            server: feeds.server(),
            feeds,
            bookmarks,
            covers,
            found: Mutex::default(),
            renewer: Mutex::default(),
        }
    }

    /// Reads them again from time to time, from now on and as long as this lasts. `report`
    /// is called from another thread when something is new.
    pub fn keep_up(&self, report: impl Fn() + Send + 'static) -> io::Result<()> {
        let (renewer, end) = mpsc::channel();
        let feeds = Arc::clone(&self.feeds);
        // Waits that long, and tells whether to go on.
        let rest = move |pause| end.recv_timeout(pause) == Err(RecvTimeoutError::Timeout);
        let renew = move |podcasts: &[_]| {
            let renewal = feeds.renew(podcasts);
            if renewal.is_new {
                report();
            }
            renewal.absent
        };
        let feeds = Arc::clone(&self.feeds);
        thread::Builder::new()
            .name("podcasts".into())
            .spawn(move || {
                loop {
                    let mut absent = renew(&feeds.ids());
                    let (mut left, mut pause) = (EVERY, AGAIN);
                    while !absent.is_empty() && pause < left {
                        if !rest(pause) {
                            return;
                        }
                        absent = renew(&absent);
                        left -= pause;
                        pause *= 2;
                    }
                    if !rest(left) {
                        return;
                    }
                }
            })?;
        let mut kept = self.renewer.lock().unwrap_or_else(PoisonError::into_inner);
        *kept = Some(renewer);
        Ok(())
    }

    /// Waits for the directories, or for the server of the feed.
    pub fn find(&self, words: &str) -> Result<Answer, Trouble> {
        if directory::is_address(words) {
            return Ok(Answer::At(Box::new(self.find_at(words)?)));
        }
        let found = Directory::default().find(words);
        let found = found.map_err(|error| Trouble::from(&error))?;
        let titles = found.into_iter().map(|it| {
            let cover = it.cover.as_deref().map(feeds::cover_at);
            self.known(found_title(it.address, it.title, it.author, cover))
        });
        Ok(Answer::Named(titles.collect()))
    }

    /// The covers of these titles are asked for from now on, in place of those of the last
    /// search.
    pub fn show(&self, found: &[Title]) {
        let found = found.iter().filter_map(|title| {
            let Id::FoundPodcast(address) = &title.id else {
                return None;
            };
            let found = Found {
                cover: Some(title.pictures.cover.clone()).filter(|it| !it.is_empty()),
                podcast: None,
            };
            Some((address.clone(), found))
        });
        *self.found() = found.collect();
    }

    fn find_at(&self, typed: &str) -> Result<Title, Trouble> {
        let podcast = self.feeds.find(typed);
        let podcast = podcast.map_err(|error| Trouble::from(&error))?;
        let title = self.remember(podcast);
        Ok(self.known(title))
    }

    /// This title, or that of the podcast which is followed at its address.
    fn known(&self, title: Title) -> Title {
        let Id::FoundPodcast(address) = &title.id else {
            return title;
        };
        let show = self.feeds.show_at(address);
        let followed = show.and_then(|show| self.of_shelf(&show.shelf));
        followed.map_or(title, |followed| Title::from(&followed))
    }

    /// What the feed at this address tells of its podcast. Waits for its server.
    pub fn look_at(&self, address: &str) -> Result<Told, Trouble> {
        let show = Show::from(&self.podcast_at(address)?);
        Ok(Told {
            facts: show.author.into_iter().collect(),
            summary: show.about,
            ..Told::default()
        })
    }

    fn podcast_at(&self, address: &str) -> Result<Podcast, Trouble> {
        let found = self.found();
        if let Some(podcast) = found.get(address).and_then(|it| it.podcast.clone()) {
            return Ok(podcast);
        }
        drop(found);
        let podcast = self
            .feeds
            .find(address)
            .map_err(|error| Trouble::from(&error))?;
        let mut found = self.found();
        found.entry(address.to_owned()).or_default().podcast = Some(podcast.clone());
        Ok(podcast)
    }

    /// Follows the podcast at this address from now on. Waits for its server, if its feed
    /// was not read yet.
    pub fn follow(&self, address: &str) -> Result<Title, NotFollowed> {
        let podcast = self.podcast_at(address);
        let mut podcast = podcast.map_err(|_| NotFollowed::Absent)?;
        podcast.followed = Timestamp::now();
        let shelf = self.feeds.follow(podcast).map_err(|error| {
            warn!(%error, "a podcast is not kept");
            NotFollowed::NotKept
        })?;
        let followed = self.of_shelf(&shelf).ok_or(NotFollowed::NotKept)?;
        Ok(Title::from(&followed))
    }

    /// Leaves a podcast out. Who follows it again finds their places in its episodes. `None`
    /// when it is not followed.
    pub fn unfollow(&self, shelf: &str) -> io::Result<Option<Title>> {
        let podcast = feeds::podcast_of(shelf).and_then(|id| self.feeds.get(id));
        let Some(podcast) = podcast else {
            return Ok(None);
        };
        self.feeds.leave(podcast.id)?;
        Ok(Some(self.remember(podcast)))
    }

    /// Keeps what the feed of a podcast that is not followed tells, and gives its title.
    fn remember(&self, podcast: Podcast) -> Title {
        let address = podcast.address().to_owned();
        let show = Show::from(&podcast);
        let found = Found {
            cover: show.cover.clone(),
            podcast: Some(podcast),
        };
        self.found().insert(address.clone(), found);
        found_title(address, show.title, show.author, show.cover)
    }

    fn found(&self) -> MutexGuard<'_, HashMap<String, Found>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// By their titles.
    fn followed(&self) -> Vec<Followed> {
        let songs = self.server.songs().unwrap_or_else(|error| {
            warn!(%error, "the episodes are not known");
            Vec::new()
        });
        let mut episodes = HashMap::<_, Vec<_>>::new();
        for song in songs {
            episodes.entry(song.shelf.clone()).or_default().push(song);
        }
        let shows = self.feeds.shows().into_iter().map(|show| {
            let mut episodes = episodes.remove(&show.shelf).unwrap_or_default();
            // Those that came out together stay in the order of the feed.
            episodes.sort_by_key(|episode| Reverse(episode.published));
            Followed { show, episodes }
        });
        shows.collect()
    }

    fn of_shelf(&self, shelf: &str) -> Option<Followed> {
        let mut followed = self.followed().into_iter();
        followed.find(|it| it.show.shelf == *shelf)
    }

    /// The episode, and where the listener is in it.
    fn left(&self, episode: &Song) -> Title {
        let title = Title {
            pictures: Pictures {
                cover: episode.cover.clone().unwrap_or_default(),
                ..Pictures::default()
            },
            ..Title::from(episode)
        };
        match self.bookmarks.of(&episode.id) {
            Some(bookmark) => title.left_at(&book(episode), &bookmark.place),
            None => title,
        }
    }

    /// Whether the listener has not begun an episode that came out since they follow its
    /// podcast.
    fn is_new(&self, show: &Show, episode: &Song) -> bool {
        let is_since = episode.published.is_some_and(|it| it > show.followed);
        is_since && self.bookmarks.of(&episode.id).is_none()
    }

    /// The episode to listen to now: the last one that the listener is in, or else the last
    /// one that they did not hear, which is the next one of a story.
    fn next<'a>(&self, followed: &'a Followed) -> Option<&'a Song> {
        let episodes = &followed.episodes;
        let place = |episode: &Song| Some(self.bookmarks.of(&episode.id)?.place);
        let begun = episodes.iter().filter_map(|episode| {
            let place = place(episode).filter(|it| !it.is_finished)?;
            Some((place.heard, episode))
        });
        let last = begun.max_by_key(|(heard, _)| *heard);
        let is_unheard = |episode: &&Song| place(episode).is_none_or(|place| !place.is_finished);
        last.map(|(_, episode)| episode)
            .or_else(|| {
                let mut episodes = episodes.iter();
                if followed.show.is_serial {
                    episodes.rfind(is_unheard)
                } else {
                    episodes.find(is_unheard)
                }
            })
            .or_else(|| episodes.first())
    }

    /// `None` when the title is not one of its own, or is gone.
    pub fn heard(&self, title: &Title) -> Option<Heard> {
        let Id::Podcast(shelf) = title.page() else {
            return None;
        };
        let followed = self.of_shelf(shelf)?;
        let episode = match &title.id {
            Id::PodcastEpisode(id) => followed.episodes.iter().find(|it| it.id == *id)?,
            _ => self.next(&followed)?,
        };
        let listening = self.bookmarks.listening(&episode.id, book(episode));
        let track = Track::of_server(episode.clone(), Arc::clone(&self.server));
        Some(Heard::Book(Box::new(listening), vec![track]))
    }
}

/// An episode is read as a book of one file.
fn book(episode: &Song) -> Book {
    Book::new(vec![File::from(episode)])
}

fn found_title(
    address: String,
    name: String,
    author: Option<String>,
    cover: Option<String>,
) -> Title {
    Title {
        id: Id::FoundPodcast(address),
        part_of: None,
        medium: Medium::Podcasts,
        name,
        number: None,
        by: author.unwrap_or_default(),
        length: None,
        added: None,
        reached: None,
        pictures: Pictures {
            cover: cover.unwrap_or_default(),
            ..Pictures::default()
        },
    }
}

/// Dated by its last episode, if it came out since the listener follows it.
impl From<&Followed> for Title {
    fn from(Followed { show, episodes }: &Followed) -> Self {
        let last = episodes.first().and_then(|episode| episode.published);
        Self {
            id: Id::Podcast(show.shelf.clone()),
            part_of: None,
            medium: Medium::Podcasts,
            name: show.title.clone(),
            number: None,
            by: show.author.clone().unwrap_or_default(),
            length: None,
            added: last.filter(|last| *last > show.followed),
            reached: None,
            pictures: Pictures {
                cover: show.cover.clone().unwrap_or_default(),
                ..Pictures::default()
            },
        }
    }
}

impl Source for Podcasts {
    fn collection(&self) -> Collection {
        let mut collection = Collection::default();
        for followed in self.followed() {
            collection.held.push(Title::from(&followed));
            for episode in &followed.episodes {
                let title = self.left(episode);
                if title.reached.is_some() {
                    collection.started.push(title);
                } else if self.is_new(&followed.show, episode) {
                    collection.held.push(title);
                }
            }
        }
        collection
    }

    /// They are read [from time to time](Self::keep_up).
    fn read_inside(&self) -> bool {
        false
    }

    fn told(&self, id: &Id) -> Option<Told> {
        let Id::Podcast(shelf) = id else {
            return None;
        };
        let followed = self.of_shelf(shelf)?;
        let next = self.next(&followed).map(|episode| self.left(episode));
        let episodes = followed.episodes.iter().map(|episode| Title {
            // Its page tells it already.
            by: String::new(),
            ..self.left(episode)
        });
        Some(Told {
            facts: followed.show.author.iter().cloned().collect(),
            is_under_way: next.is_some_and(|it| it.reached.is_some()),
            sections: vec![Section::of_titles(Heading::Parts, Layout::List, episodes)],
            summary: followed.show.about,
        })
    }

    fn picture(&self, id: &Id, picture: Picture) -> Option<Vec<u8>> {
        if picture != Picture::Cover {
            return None;
        }
        let name = match id {
            Id::Podcast(shelf) => {
                let mut shows = self.feeds.shows().into_iter();
                shows.find(|it| it.shelf == *shelf)?.cover?
            }
            Id::FoundPodcast(address) => self.found().get(address)?.cover.clone()?,
            Id::PodcastEpisode(episode) | Id::Song(episode) => {
                let mut songs = self.server.songs().ok()?.into_iter();
                songs.find(|it| it.id == *episode)?.cover?
            }
            _ => return None,
        };
        let (server, asked) = (Arc::clone(&self.server), name.clone());
        let fetch = move || server.cover(&asked, WIDEST);
        let cover = match &self.covers {
            Some(covers) => covers.get(&name, fetch),
            None => fetch(),
        };
        cover.unwrap_or_else(|error| {
            warn!(%error, "a cover is not read");
            None
        })
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::path::Path;

    use bathynomos_audio_core::book::{Bookmark, Place};

    use super::*;

    /// The address of a feed, which a server gives as long as the test lasts.
    fn feed(kind: &str) -> io::Result<String> {
        let item = |name: &str, year: u32| {
            format!(
                r#"<item><guid>{name}</guid><title>{name}</title><enclosure url="{name}.mp3"/>
                <pubDate>Sat, 01 Jan {year} 08:00:00 GMT</pubDate>
                <itunes:duration>100</itunes:duration></item>"#
            )
        };
        let (last, middle, first) = (
            item("Last", 2095),
            item("Middle", 2022),
            item("First", 2011),
        );
        let feed = format!(
            r#"<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
            <channel><title>Tides</title><itunes:author>Ada Morel</itunes:author>
            <itunes:type>{kind}</itunes:type>{last}{middle}{first}</channel></rss>"#
        );
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}/tides", listener.local_addr()?);
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let head = BufReader::new(&stream).lines();
                head.map_while(Result::ok)
                    .take_while(|it| !it.is_empty())
                    .count();
                let length = feed.len();
                // A client that leaves early fails its own test.
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 \r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{feed}"
                );
            }
        });
        Ok(address)
    }

    /// Follows the podcast at this address.
    fn podcasts(directory: &Path, address: &str) -> Result<Podcasts, Box<dyn Error>> {
        let feeds = Feeds::open(directory.join("podcasts"));
        feeds.follow(feeds.find(address)?)?;
        let bookmarks = Arc::new(Bookmarks::open(&directory.join("heard.json"))?);
        Ok(Podcasts::new(Arc::new(feeds), bookmarks, None))
    }

    /// What plays of this title, by its name.
    fn plays(podcasts: &Podcasts, title: &Title) -> Option<(String, Duration)> {
        let Heard::Book(listening, tracks) = podcasts.heard(title)? else {
            return None;
        };
        let (file, at) = listening.heard();
        Some((tracks.get(file)?.song().title.clone(), at))
    }

    impl Podcasts {
        fn leave_at(
            &self,
            episode: &Title,
            at: u64,
            is_finished: bool,
        ) -> Result<(), Box<dyn Error>> {
            let Id::PodcastEpisode(id) = &episode.id else {
                return Err("it is no episode".into());
            };
            let place = Place {
                file: id.clone(),
                at: Duration::from_secs(at),
                is_finished,
                heard: Timestamp::now(),
            };
            let bookmark = Bookmark { place, speed: 1.0 };
            Ok(self.bookmarks.keep(id.clone(), bookmark)?)
        }
    }

    #[test]
    fn what_came_out_since_is_new_until_it_is_begun() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let podcasts = podcasts(directory.path(), &feed("episodic")?)?;
        let held = podcasts.collection().held;
        let [tides, last] = &held[..] else {
            panic!("{held:?}");
        };
        assert_eq!((&tides.name[..], &tides.by[..]), ("Tides", "Ada Morel"));
        assert_eq!((&last.name[..], &last.by[..]), ("Last", "Tides"));
        assert_eq!(last.page(), &tides.id);
        assert_eq!(
            plays(&podcasts, last),
            Some(("Last".into(), Duration::ZERO))
        );

        podcasts.leave_at(last, 50, false)?;
        let collection = podcasts.collection();
        assert_eq!(collection.held, held[..1]);
        let started = collection.started.iter();
        let shares: Vec<_> = started.filter_map(|it| Some(it.reached?.share)).collect();
        assert_eq!(shares, [0.5]);
        // A little before, to find the thread again.
        let expected = ("Last".into(), Duration::from_secs(45));
        assert_eq!(plays(&podcasts, tides), Some(expected));
        let told = podcasts.told(&tides.id).ok_or("it is gone")?;
        assert!(told.is_under_way);
        assert_eq!(told.sections[0].entries.len(), 3);
        Ok(())
    }

    #[test]
    fn a_podcast_is_found_by_its_address_then_followed_or_not() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let podcasts = podcasts(directory.path(), &feed("episodic")?)?;
        let address = feed("episodic")?;
        let find = || podcasts.find(&address).map_err(|it| format!("{it:?}"));
        let found = find()?;
        let id = Id::FoundPodcast(address.clone());
        let Answer::At(title) = found else {
            return Err("it was looked for by its name".into());
        };
        assert_eq!(title.id, id);
        let told = podcasts.look_at(&address).map_err(|it| format!("{it:?}"))?;
        assert_eq!(told.facts, ["Ada Morel"]);

        let followed = podcasts.follow(&address).map_err(|it| format!("{it:?}"))?;
        assert_eq!(find()?, Answer::At(Box::new(followed.clone())));
        assert!(podcasts.told(&followed.id).is_some());
        let Id::Podcast(shelf) = &followed.id else {
            return Err("it is no podcast".into());
        };
        let told = podcasts.told(&followed.id).ok_or("it is gone")?;
        let mut episodes = told.sections[0].entries.iter().filter_map(|it| it.title());
        let episode = episodes.next().ok_or("it has none")?;
        podcasts.leave_at(episode, 50, false)?;
        let left = podcasts.unfollow(shelf)?;
        assert_eq!(left.map(|it| it.id), Some(id));
        assert!(podcasts.told(&followed.id).is_none());
        assert_eq!(podcasts.unfollow(shelf)?, None);

        // As another run finds it.
        podcasts.found().clear();
        let again = podcasts.follow(&address).map_err(|it| format!("{it:?}"))?;
        assert_eq!(again.id, followed.id);
        let expected = ("Last".into(), Duration::from_secs(45));
        assert_eq!(plays(&podcasts, &again), Some(expected));
        Ok(())
    }

    #[test]
    fn a_story_goes_on_from_its_start_and_the_others_from_their_end() -> Result<(), Box<dyn Error>>
    {
        for (kind, order) in [
            ("serial", ["First", "Middle", "Last", "Last"]),
            ("episodic", ["Last", "Middle", "First", "Last"]),
        ] {
            let directory = tempfile::tempdir()?;
            let podcasts = podcasts(directory.path(), &feed(kind)?)?;
            let tides = podcasts.collection().held.remove(0);
            for expected in order {
                let (name, _) = plays(&podcasts, &tides).ok_or("nothing plays")?;
                assert_eq!(name, expected, "{kind}");
                let told = podcasts.told(&tides.id).ok_or("it is gone")?;
                let mut episodes = told.sections[0].entries.iter().filter_map(|it| it.title());
                let episode = episodes
                    .find(|it| it.name == name)
                    .ok_or("it is not told")?;
                podcasts.leave_at(episode, 100, true)?;
            }
        }
        Ok(())
    }
}
