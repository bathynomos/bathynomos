//! bathynomos-film-reader-ffmpeg: FFmpeg, in a process that can do nothing but read the film
//! that it is given as its standard input. Its standard output is a socket, where tasks come
//! and where it answers them, until the application leaves.

use std::fs::File;
use std::io;
use std::os::fd::AsFd as _;

use anyhow::Context as _;
use bathynomos_film_reader::wire::{self, Answer, Task};
use ffmpeg_next::log::{self, Level};

use film::{Error, Film};

mod film;
mod frames;
mod scaler;
mod tone;

/// More than any film takes, in bytes of memory and seconds of the processor.
const MOST_MEMORY: u64 = 2 << 30;
const MOST_WORK: u64 = 60 * 60;

fn main() -> anyhow::Result<()> {
    ffmpeg_next::init()?;
    log::set_level(Level::Fatal);
    bathynomos_confined::confine(MOST_MEMORY, MOST_WORK).context("the process is not confined")?;
    let line = || Ok::<_, io::Error>(File::from(io::stdout().as_fd().try_clone_to_owned()?));
    let (mut tasks, mut answers) = (line()?, line()?);
    let mut film = None;
    while let Some((task, _)) = wire::receive(&mut tasks)? {
        let (answer, file) = match answer(&mut film, task) {
            Ok(answer) => answer,
            Err(error) if error.is_of_drive() => (Answer::Unread(error.to_string()), Vec::new()),
            Err(error) => (Answer::Missing(error.to_string()), Vec::new()),
        };
        wire::send(&mut answers, &answer, &file)?;
    }
    Ok(())
}

/// The film is opened for the first task, and serves the others.
fn answer(film: &mut Option<Film>, task: Task) -> Result<(Answer, Vec<u8>), Error> {
    let film = match film {
        Some(film) => film,
        None => film.insert(Film::open()?),
    };
    let picture = match task {
        Task::About => return Ok((Answer::About(film.about()), Vec::new())),
        Task::Cover => return Ok((Answer::Cover, film.cover()?)),
        Task::Telling { width } => film.telling(width)?,
        Task::At { position, width } => film.at(position, width)?,
    };
    let (width, height) = (picture.width(), picture.height());
    Ok((Answer::Picture { width, height }, frames::jpeg(&picture)?))
}
