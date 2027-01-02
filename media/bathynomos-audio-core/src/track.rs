//! A song that can play, wherever it is kept.

use std::fs::File;
use std::io;
use std::sync::Arc;

use crate::drive::Found;
use crate::library::Song;
use crate::lyrics::Lyrics;

/// Two of them are the same only when one was cloned from the other.
#[derive(Debug, Clone)]
pub struct Track(Arc<(Song, Found)>);

impl Track {
    pub fn new(song: Song, found: Found) -> Self {
        Self(Arc::new((song, found)))
    }

    pub fn song(&self) -> &Song {
        &self.0.0
    }

    pub fn open(&self) -> io::Result<File> {
        self.0.1.open()
    }

    pub fn lyrics(&self) -> io::Result<Option<Lyrics>> {
        self.0.1.lyrics()
    }
}

impl PartialEq for Track {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
