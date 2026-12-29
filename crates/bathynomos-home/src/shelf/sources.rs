//! What a device that keeps games without importing them has to know of one that it found: the
//! id that an import would give it, and the files to send to a console, whose own import then
//! finds the same game.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::Path;

use bathynomos_game_files::files::{At, CONTENT_DIR};
use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::package::{self, Package, PackageError};
use bathynomos_game_files::scan::{FoundGame, Source};
use bathynomos_game_files::titles::Holds;
use bathynomos_save::Digest;

/// What a file of an imported game holds.
#[derive(Clone, Debug)]
pub(super) struct Data<'a> {
    /// The path of the game, which is the archive for an entry.
    source: &'a Path,
    at: At,
    size: u64,
    /// Where it is in the file, if the file holds more than the game.
    part: Option<Range<u64>>,
}

/// Which data of a file it is, besides the whole of it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Place {
    /// What the file holds from this byte on.
    Part(u64),
    /// An entry of the archive that the file is.
    Entry(usize),
}

impl Data<'_> {
    /// The file that holds it: itself, or the archive it is in.
    pub(super) fn path(&self) -> &Path {
        match &self.at {
            At::File(path) => path,
            At::Entry(_) | At::Written(_) => self.source,
        }
    }

    pub(super) fn size(&self) -> u64 {
        self.size
    }

    /// What an import writes itself, such as the list of the discs of a set.
    pub(super) fn written(&self) -> Option<Digest> {
        match &self.at {
            At::Written(text) => Some(Digest::of(text.as_bytes())),
            At::File(_) | At::Entry(_) => None,
        }
    }

    /// `None` when it is the whole file.
    pub(super) fn place(&self) -> Option<Place> {
        match self.at {
            At::Entry(index) => Some(Place::Entry(index)),
            At::File(_) | At::Written(_) => self.part.as_ref().map(|part| Place::Part(part.start)),
        }
    }

    /// Its SHA-256, as an import computes it.
    pub(super) fn digest(&self, interrupt: &Interrupt) -> Result<Digest, PackageError> {
        match &self.at {
            At::File(path) => {
                let mut file = File::open(path).map_err(package::from_io)?;
                let start = self.part.as_ref().map_or(0, |part| part.start);
                file.seek(SeekFrom::Start(start))
                    .map_err(package::from_io)?;
                self.read(file, interrupt)
            }
            At::Entry(index) => {
                let mut archive = package::open(self.source)?;
                let mut entry = archive.by_index(*index).map_err(package::from_zip)?;
                let before = self.part.as_ref().map_or(0, |part| part.start);
                let skipped = (&mut entry).take(before);
                io::copy(&mut Stoppable::new(skipped, interrupt), &mut io::sink())
                    .map_err(package::from_io)?;
                let digest = self.read(&mut entry, interrupt)?;
                // An archive finds damage only at the end of a file.
                io::copy(&mut Stoppable::new(entry, interrupt), &mut io::sink())
                    .map_err(package::from_io)?;
                Ok(digest)
            }
            At::Written(text) => self.read(text.as_bytes(), interrupt),
        }
    }

    fn read(&self, reader: impl Read, interrupt: &Interrupt) -> Result<Digest, PackageError> {
        let content = Stoppable::new(reader.take(self.size), interrupt);
        let (digest, size) = Digest::of_reader(content).map_err(package::from_io)?;
        if size == self.size {
            Ok(digest)
        } else {
            Err(PackageError::Damaged)
        }
    }
}

/// A file of a game as an import writes it on a console.
pub(super) struct Imported<'a> {
    /// Below the directory of the game.
    pub path: String,
    pub data: Data<'a>,
    /// Whether the id of the game is made of it.
    pub makes_id: bool,
}

/// What an import makes of `game`. A set of discs that completes a game of a console takes the
/// id of that game there.
pub(super) fn imported(game: &FoundGame) -> Vec<Imported<'_>> {
    let source = game.path();
    if !game.files.is_empty() {
        let files = game.files.iter().map(|file| Imported {
            path: format!("{CONTENT_DIR}/{}", file.path),
            data: Data {
                source,
                at: file.found.at.clone(),
                size: file.found.size,
                part: None,
            },
            makes_id: file.data,
        });
        return files.collect();
    }
    let data = Data {
        source,
        at: match &game.source {
            Source::ZipEntry { entry, .. }
            | Source::Package {
                package: Package { game: entry, .. },
                ..
            } => At::Entry(entry.index),
            Source::File { path } | Source::Folder { path } | Source::Installer { path, .. } => {
                At::File(path.clone())
            }
        },
        size: game.size,
        part: match &game.holds {
            Holds::GameIn(_, part) => Some(part.clone()),
            Holds::Game(_) | Holds::Title(_) => None,
        },
    };
    vec![Imported {
        path: game.file_on_console(),
        data,
        makes_id: true,
    }]
}

/// The files from which an import elsewhere finds the same game, when they keep their places
/// below its [`folder`]: an archive as it is, a list with its discs, a sheet with its tracks,
/// all that the folder of a Windows game holds, and the image beside any of them. The one that
/// says what the game is comes first.
pub(super) fn of(game: &FoundGame) -> Vec<&Path> {
    let itself = match &game.source {
        Source::Folder { .. } => None,
        _ => Some(game.path()),
    };
    let files = game.files.iter().map(|file| &file.found.at);
    let cover = game.cover.as_ref().map(|cover| &cover.at);
    let mut sources: Vec<_> = itself
        .into_iter()
        .chain(files.chain(cover).filter_map(on_disk))
        .collect();
    let mut seen = HashSet::new();
    sources.retain(|path| seen.insert(*path));
    sources
}

/// The folder that all the sources of `game` are below. That of a Windows game is the one its
/// own folder is in, since the name of that folder is the title.
pub(super) fn folder(game: &FoundGame) -> &Path {
    game.path().parent().unwrap_or(game.path())
}

/// The source that [`FoundGame::read_cover`] reads.
pub(super) fn of_cover(game: &FoundGame) -> Option<&Path> {
    let cover = game.cover.as_ref()?;
    Some(on_disk(&cover.at).unwrap_or(game.path()))
}

fn on_disk(at: &At) -> Option<&Path> {
    match at {
        At::File(path) => Some(path),
        At::Entry(_) | At::Written(_) => None,
    }
}

/// What is read until `interrupt` is set.
pub(super) struct Stoppable<'a, R> {
    reader: R,
    interrupt: &'a Interrupt,
}

impl<'a, R> Stoppable<'a, R> {
    pub(super) fn new(reader: R, interrupt: &'a Interrupt) -> Self {
        Self { reader, interrupt }
    }
}

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.interrupt.get().is_some() {
            return Err(io::Error::other("the look was stopped"));
        }
        self.reader.read(buffer)
    }
}
