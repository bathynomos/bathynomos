//! Films and series, as titles.

use std::time::Duration;

use bathynomos_film_core::library::{self, EpisodeVideo, Kind, Library, Started};

use crate::page::{Heading, Layout, Section};
use crate::title::{Id, Medium, Number, Pictures, Reached, Title};

impl From<&library::Title> for Title {
    fn from(title: &library::Title) -> Self {
        let (id, medium) = match title.kind {
            Kind::Film => (Id::Film(title.id.clone()), Medium::Films),
            Kind::Series => (Id::Series(title.id.clone()), Medium::Series),
        };
        let (poster, scene) = (&title.pictures.poster, &title.pictures.backdrop);
        let (poster, scene) = (poster.as_ref(), scene.as_ref());
        Self {
            id,
            part_of: None,
            medium,
            name: title.name.clone(),
            number: None,
            by: String::new(),
            length: title
                .length
                .and_then(|it| Duration::try_from_secs_f64(it).ok()),
            added: title.added,
            reached: None,
            pictures: Pictures {
                // Without a poster, it is a part of the scene.
                cover: poster.or(scene).cloned().unwrap_or_default(),
                // The other way round, the poster is better than nothing.
                scene: scene.or(poster).cloned(),
                logo: title.pictures.logo.clone(),
            },
        }
    }
}

impl Title {
    /// What the viewer goes on with, but what they set aside.
    pub fn watched(library: &Library) -> Vec<Self> {
        let started = library.started.iter();
        started
            .filter(|started| !library.set_aside.contains(&started.title))
            .filter_map(|started| Some(Self::from(library.title(&started.title)?).left_in(started)))
            .collect()
    }

    /// An episode of this series.
    pub fn episode(&self, video: &EpisodeVideo) -> Self {
        let started = video.start("");
        let is_started = !video.watched && video.position > 0.0;
        let episode = self.clone().left_in(&started);
        let length = video
            .length
            .and_then(|it| Duration::try_from_secs_f64(it).ok());
        Self {
            added: None,
            length: length.or(episode.length),
            reached: episode.reached.filter(|_| is_started),
            pictures: Pictures {
                cover: video.episode.still.clone().unwrap_or_default(),
                ..episode.pictures
            },
            ..episode
        }
    }

    /// The seasons of this series.
    pub fn seasons(&self, episodes: &[EpisodeVideo]) -> Vec<Section> {
        let seasons = library::seasons(episodes).into_iter();
        let seasons = seasons.map(|places| {
            let season = episodes[places.start].episode.season.filter(|it| *it > 0);
            let episodes = episodes[places].iter().map(|video| self.episode(video));
            Section::of_titles(Heading::Season(season), Layout::Line, episodes)
        });
        seasons.collect()
    }

    /// The film, or the episode of this series.
    fn left_in(self, started: &Started) -> Self {
        let share = started
            .length
            .filter(|length| *length > 0.0)
            .map_or(0.0, |length| (started.position / length).clamp(0.0, 1.0));
        let reached = Some(Reached {
            share,
            at: started.date,
        });
        match &started.episode {
            Some(episode) => Self {
                id: Id::Episode(started.video.clone()),
                part_of: Some(self.id),
                name: episode.name.clone(),
                number: episode.number.map(|number| Number::Episode {
                    season: episode.season.filter(|it| *it > 0),
                    number,
                }),
                by: self.name,
                reached,
                ..self
            },
            None => Self { reached, ..self },
        }
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_film_core::library::{Episode, Pictures, Watched};

    use super::*;

    fn title(id: &str, kind: Kind) -> library::Title {
        library::Title {
            id: id.to_owned(),
            kind,
            name: id.to_uppercase(),
            year: None,
            synopsis: String::new(),
            genres: Vec::new(),
            length: None,
            added: None,
            watched: Watched::Never,
            pictures: Pictures::default(),
            original_language: None,
            is_listed: false,
            on_drive: false,
            is_downloaded: false,
        }
    }

    fn started(title: &str, episode: Option<&str>, length: Option<f64>) -> Started {
        Started {
            title: title.to_owned(),
            video: episode.unwrap_or(title).to_owned(),
            episode: episode.map(|name| Episode {
                name: name.to_owned(),
                season: Some(1),
                number: Some(2),
                still: None,
            }),
            position: 30.0,
            length,
            date: None,
            on_drive: false,
        }
    }

    #[test]
    fn a_series_is_resumed_by_its_episode() {
        let library = Library {
            titles: vec![title("film", Kind::Film), title("series", Kind::Series)],
            started: vec![
                started("series", Some("pilot"), Some(120.0)),
                started("film", None, None),
            ],
            ..Library::default()
        };
        let [pilot, film] = &Title::watched(&library)[..] else {
            panic!("something else is under way");
        };
        assert_eq!((&*pilot.name, &*pilot.by), ("pilot", "SERIES"));
        assert_eq!(pilot.page(), &Id::Series("series".into()));
        assert_eq!(pilot.reached.map(|it| it.share), Some(0.25));
        assert_eq!(film.page(), &Id::Film("film".into()));
        // How long it is, nobody knows.
        assert_eq!(film.reached.map(|it| it.share), Some(0.0));
    }

    #[test]
    fn an_episode_is_a_part_of_its_series() {
        let series = Title::from(&title("series", Kind::Series));
        let video = |position, watched| EpisodeVideo {
            video: "pilot".to_owned(),
            episode: Episode {
                name: "Pilot".to_owned(),
                season: Some(1),
                number: Some(1),
                still: None,
            },
            synopsis: String::new(),
            length: Some(120.0),
            size: None,
            position,
            watched,
            date: None,
            on_drive: false,
        };
        let started = series.episode(&video(30.0, false));
        assert_eq!(started.id, Id::Episode("pilot".to_owned()));
        assert_eq!(started.page(), &series.id);
        assert_eq!(started.reached.map(|it| it.share), Some(0.25));
        assert_eq!(series.episode(&video(0.0, false)).reached, None);
        assert_eq!(series.episode(&video(30.0, true)).reached, None);
    }

    #[test]
    fn what_was_set_aside_is_not_resumed() {
        let library = Library {
            titles: vec![title("film", Kind::Film)],
            started: vec![started("film", None, None)],
            set_aside: ["film".to_owned()].into(),
            ..Library::default()
        };
        assert_eq!(Title::watched(&library), []);
    }
}
