//! A film that a program of its own plays: what it is asked, what it tells, and its pictures.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::error;

use crate::process::{FILM, Process};
use crate::surfaces::{Picture, Screen, Shape};

/// What the program has to do.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Order {
    /// Opens the film that comes with it, with the subtitles of the other files, and waits
    /// at this place, in seconds, for the order to play.
    Open(f64),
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
    /// How many times larger than usual the subtitles are.
    SizeSubtitles(f64),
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
    Lasts(f64),
    /// The picture at this place, in seconds, is shown.
    Reached(f64),
    /// It shows its first picture, or the one where it was last sent.
    Arrived,
    /// It stands still until more of it is read, or no more.
    Starved(bool),
    Ended,
    Failed,
    /// The program itself failed, as a damaged film can make it. Another takes the next
    /// film.
    Gone,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Opened {
    /// What is written in it.
    pub title: Option<String>,
    /// Whether it can go to another place.
    pub seekable: bool,
    /// Where each scene starts, in order.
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
    /// The place, among the files of subtitles that came with the film, of the one that it
    /// is in.
    pub file: Option<usize>,
}

/// What the program sends: a report, or what concerns the pictures alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Told {
    Report(Report),
    /// The next pictures are in the files that come with it.
    Surfaces(Shape),
    /// The picture in this place of the last surfaces is the one to show.
    Drawn(usize),
}

/// Plays one film at a time, in a program that lasts until it is dropped.
pub struct Projector {
    program: PathBuf,
    take: Arc<dyn Fn(Report) + Send + Sync>,
    show: Arc<dyn Fn(Picture) + Send + Sync>,
    running: Option<Process>,
    size: (u32, u32),
    /// Of the subtitles.
    scale: f64,
}

impl Projector {
    /// Calls `report` with what happens to the films, and `show` with their pictures, from
    /// other threads.
    pub fn new(
        program: &Path,
        report: impl Fn(Report) + Send + Sync + 'static,
        show: impl Fn(Picture) + Send + Sync + 'static,
    ) -> Self {
        Self {
            program: program.to_owned(),
            take: Arc::new(report),
            show: Arc::new(show),
            running: None,
            size: (0, 0),
            scale: 1.0,
        }
    }

    /// Opens a film, and waits at `position`, in seconds.
    pub fn open(&mut self, film: File, subtitles: Vec<File>, position: f64) -> io::Result<()> {
        // What is left of the film before would be taken for this one.
        let process = self
            .running
            .insert(start(&self.program, &self.take, &self.show)?);
        let (width, height) = self.size;
        process.order(&Order::Fit(width, height), NONE)?;
        process.order(&Order::SizeSubtitles(self.scale), NONE)?;
        let files: Vec<_> = [film].into_iter().chain(subtitles).collect();
        process.order(&Order::Open(position), &files)
    }

    /// It is about the film that is open, if there is one.
    pub fn obey(&mut self, order: Order) {
        match order {
            Order::Fit(width, height) => self.size = (width, height),
            Order::SizeSubtitles(scale) => self.scale = scale,
            _ => {}
        }
        if let Some(process) = &self.running
            && let Err(error) = process.order(&order, NONE)
        {
            error!(?order, %error, "the film did not obey");
        }
    }

    pub fn close(&mut self) {
        self.running = None;
    }
}

const NONE: &[File] = &[];

fn start(
    program: &Path,
    take: &Arc<dyn Fn(Report) + Send + Sync>,
    show: &Arc<dyn Fn(Picture) + Send + Sync>,
) -> io::Result<Process> {
    let (take, show) = (Arc::clone(take), Arc::clone(show));
    let screen = Arc::new(Screen::default());
    let seen = Arc::clone(&screen);
    let process = Process::start(program, FILM, move |told| match told {
        None => take(Report::Gone),
        Some((Told::Report(report), _)) => take(report),
        Some((Told::Surfaces(shape), files)) => {
            if let Err(error) = seen.take(shape, files) {
                error!(%error, "the pictures of the film are not shown");
            }
        }
        Some((Told::Drawn(place), _)) => {
            if let Some(picture) = seen.picture(place) {
                show(picture);
            }
        }
    })?;
    screen.answer(process.wire());
    Ok(process)
}
