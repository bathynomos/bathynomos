//! What is asked of the library that reads inside the files of films.

use std::io;
use std::path::Path;

use crate::drive::Contents;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub trait Decoder: Send + Sync {
    /// What a file holds. An error comes from the drive.
    fn contents(&self, file: &Path) -> io::Result<Contents>;

    /// The file of the cover that the maker of a film gave it.
    fn cover(&self, film: &Path) -> Result<Vec<u8>, Error>;

    /// A JPEG picture of a moment of a film that shows something, at most
    /// `width` wide. The moment is the same for every width.
    fn frame(&self, film: &Path, width: u32) -> Result<Vec<u8>, Error>;
}

/// Decodes nothing, for the tests that have no film.
#[cfg(test)]
pub struct NoFilm;

#[cfg(test)]
impl Decoder for NoFilm {
    fn contents(&self, _: &Path) -> io::Result<Contents> {
        Ok(Contents::Other)
    }

    fn cover(&self, _: &Path) -> Result<Vec<u8>, Error> {
        Err("no film".into())
    }

    fn frame(&self, _: &Path, _: u32) -> Result<Vec<u8>, Error> {
        Err("no film".into())
    }
}
