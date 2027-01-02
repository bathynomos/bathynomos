//! A song that can play, wherever it is kept.

use std::fmt::{self, Debug, Formatter};
use std::fs::File;
use std::io;
use std::sync::Arc;

use bathynomos_kit::remote::Remote;
use bathynomos_player::given;

use crate::book::Mark;
use crate::drive::Found;
use crate::library::Song;
use crate::lyrics::Lyrics;
use crate::server::Server;

/// Two of them are the same only when one was cloned from the other.
#[derive(Clone)]
pub struct Track(Arc<(Song, Keeper)>);

enum Keeper {
    Drive(Found),
    Server(Arc<dyn Server>),
}

impl Track {
    pub fn new(song: Song, found: Found) -> Self {
        Self(Arc::new((song, Keeper::Drive(found))))
    }

    /// `server` knows the song by its identifier.
    pub fn of_server(song: Song, server: Arc<dyn Server>) -> Self {
        Self(Arc::new((song, Keeper::Server(server))))
    }

    pub fn song(&self) -> &Song {
        &self.0.0
    }

    /// What to give the program that plays.
    pub fn open(&self) -> io::Result<File> {
        match &self.0.1 {
            Keeper::Drive(found) => found.open(),
            Keeper::Server(server) => {
                let (server, id) = (Arc::clone(server), self.song().id.clone());
                given::give(Remote::new(move |start, length, version| {
                    Ok(server.part(&id, start, length, version)?)
                }))
            }
        }
    }

    pub fn lyrics(&self) -> io::Result<Option<Lyrics>> {
        match &self.0.1 {
            Keeper::Drive(found) => found.lyrics(),
            Keeper::Server(server) => server.lyrics(&self.song().id).map_err(io::Error::other),
        }
    }

    /// The chapters that are told beside its file, where they are.
    pub fn marks(&self) -> io::Result<Option<Vec<Mark>>> {
        match &self.0.1 {
            Keeper::Drive(_) => Ok(None),
            Keeper::Server(server) => server.marks(&self.song().id).map_err(io::Error::other),
        }
    }
}

impl PartialEq for Track {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Debug for Track {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Track").field(self.song()).finish()
    }
}
