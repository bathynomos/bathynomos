//! What reads inside the files of films for the pages: the program that does nothing else.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bathynomos_film_core::decoder::{Decoder, Error};
use bathynomos_film_core::drive::{Contents, Written};
use bathynomos_film_core::thumbnails::{self, Open, Taken, Thumbnail, WIDTH};
use bathynomos_film_reader::{self as reader, About, Film};

pub struct FilmReader {
    program: PathBuf,
}

impl FilmReader {
    /// The `program` is that of [`bathynomos_film_reader::PROGRAM`].
    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }

    fn open(&self, film: &Path) -> io::Result<Film> {
        Film::open(&self.program, File::open(film)?)
    }

    /// The pictures of the seek bar of a film, which is read a second time.
    pub fn thumbnails(&self, film: PathBuf) -> Open {
        let program = self.program.clone();
        Arc::new(move || {
            let film = File::open(&film).and_then(|film| Film::open(&program, film));
            let film = film.map_err(|error| thumbnails::Error::Film(error.into()))?;
            Ok(Box::new(Moments(film)))
        })
    }
}

impl Decoder for FilmReader {
    fn contents(&self, file: &Path) -> io::Result<Contents> {
        match self.open(file)?.about() {
            Ok(About {
                title,
                length,
                has_cover,
            }) => Ok(Contents::Video(Written {
                title,
                length,
                has_cover,
            })),
            Err(reader::Error::Missing(_)) => Ok(Contents::Other),
            Err(reader::Error::Unread(error)) => Err(error),
        }
    }

    fn cover(&self, film: &Path) -> Result<Vec<u8>, Error> {
        Ok(self.open(film)?.cover()?)
    }

    fn frame(&self, film: &Path, width: u32) -> Result<Vec<u8>, Error> {
        Ok(self.open(film)?.telling(width)?.jpeg)
    }
}

struct Moments(Film);

impl Taken for Moments {
    fn at(&mut self, position: f64) -> Result<Thumbnail, thumbnails::Error> {
        let picture = self.0.at(position, WIDTH);
        let picture = picture.map_err(|error| thumbnails::Error::Film(error.into()))?;
        Ok(Thumbnail {
            proportions: f64::from(picture.width) / f64::from(picture.height),
            jpeg: picture.jpeg.into(),
            area: None,
        })
    }
}
