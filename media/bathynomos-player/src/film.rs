//! A film that a program of its own plays: what it is asked, what it tells, and its pictures.

use std::fs::File;
use std::io;
use std::iter;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::error;

use crate::process::{FILM, Process};
use crate::surfaces::{Layout, Picture, Screen, Shape};
use crate::times;

/// What the program has to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Order {
    /// Opens the film that comes with it, and waits for the order to play.
    Open {
        /// In seconds.
        position: f64,
        /// What tells the other files, which are subtitles, in [`Track::file`].
        subtitles: Vec<usize>,
    },
    Play,
    Pause,
    /// Goes to this place, in seconds.
    Seek(f64),
    /// By [`Track::id`].
    Speak {
        voice: i64,
        /// Whether they are raised over the rest of the sound.
        clear: bool,
    },
    /// By the same.
    Subtitles {
        shown: Option<i64>,
        /// At the top of the picture.
        second: Option<i64>,
    },
    PutSubtitles(Height),
    /// The pictures have this size from now on, in pixels.
    Fit(u32, u32),
    /// The application has no more use for the picture in this place of these surfaces.
    Free {
        surfaces: u64,
        place: usize,
    },
}

/// Where the subtitles are over the picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Height {
    #[default]
    Bottom,
    /// Above the title and the buttons.
    Middle,
    /// Away from an open list.
    Top,
    /// The film is searched: they are those of the place that is left.
    Hidden,
}

/// What happens to the film.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Report {
    Opened(Opened),
    /// It is this long, in seconds, as far as is known now.
    Lasts(#[serde(deserialize_with = "times::seconds")] f64),
    /// The picture at this place, in seconds, is shown.
    Reached(#[serde(deserialize_with = "times::seconds")] f64),
    /// It shows its first picture, or the one where it was last sent.
    Arrived,
    /// It stands still until more of it is read, or no more.
    Starved(bool),
    Ended,
    Failed,
    /// The chip draws no more pictures: it is to be opened again without.
    Undrawn,
    /// The program itself failed, as a damaged film can make it.
    Gone,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Opened {
    /// What is written in it.
    pub title: Option<String>,
    /// Whether it can go to another place.
    pub seekable: bool,
    /// Where each scene starts, in order.
    #[serde(deserialize_with = "times::all_seconds")]
    pub scenes: Vec<f64>,
    pub voices: Vec<Track>,
    pub subtitles: Vec<Track>,
}

/// Voices or subtitles, as the film describes them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: i64,
    /// A code, of any kind.
    pub language: String,
    pub title: String,
    pub is_default: bool,
    pub is_forced: bool,
    /// Made for those who do not see, or do not hear.
    pub is_for_impaired: bool,
    pub channels: u32,
    /// How many times something shows, when it is known.
    pub lines: Option<u64>,
    /// They are pictures, which have a size and a place of their own.
    pub is_drawn: bool,
    /// What told the file of subtitles that it is in, as in [`Order::Open`].
    pub file: Option<usize>,
}

/// What the program sends: a report, or what concerns the pictures alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Told {
    Report(Report),
    /// The next pictures are in the files that come with it.
    Surfaces(Shape),
    /// As above, in the memory of the chip.
    Buffers(Shape, Vec<Layout>),
    /// The picture in this place of the last surfaces is the one to show.
    Drawn(usize),
}

/// Plays one film, in a program that ends once this is dropped.
pub struct Projector(Process);

impl Projector {
    /// Starts the program. Calls `report` with what happens to the film, and `show` with its
    /// pictures, from another thread. They are in the memory of the `chip`, told by the path
    /// of its render node, if the program can draw there.
    pub fn start(
        program: &Path,
        chip: Option<&str>,
        report: impl Fn(Report) + Send + 'static,
        show: impl Fn(Picture) + Send + 'static,
    ) -> io::Result<Self> {
        let screen = Arc::new(Screen::default());
        let seen = Arc::clone(&screen);
        let task: Vec<_> = iter::once(FILM).chain(chip).collect();
        let process = Process::start(program, &task, move |told| match told {
            None => report(Report::Gone),
            Some((Told::Report(told), _)) => report(told),
            Some((Told::Surfaces(shape), files)) => complain(seen.take(shape, files)),
            Some((Told::Buffers(shape, layouts), files)) => {
                complain(seen.take_buffers(shape, layouts, files));
            }
            Some((Told::Drawn(place), _)) => {
                if let Some(picture) = seen.picture(place) {
                    show(picture);
                }
            }
        })?;
        screen.answer(process.wire());
        Ok(Self(process))
    }

    /// Opens a film and waits at `position`, in seconds. What is with each file of subtitles
    /// tells it in [`Track::file`].
    pub fn open(&self, film: File, subtitles: Vec<(usize, File)>, position: f64) -> io::Result<()> {
        let (subtitles, files): (_, Vec<_>) = subtitles.into_iter().unzip();
        let files: Vec<_> = [film].into_iter().chain(files).collect();
        let order = Order::Open {
            position,
            subtitles,
        };
        self.0.order(&order, &files)
    }

    pub fn obey(&self, order: Order) {
        if let Err(error) = self.0.order(&order, &[] as &[File]) {
            error!(?order, %error, "the film did not obey");
        }
    }
}

fn complain(taken: io::Result<()>) {
    if let Err(error) = taken {
        error!(%error, "the pictures of the film are not shown");
    }
}
