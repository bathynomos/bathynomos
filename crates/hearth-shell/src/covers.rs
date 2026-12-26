//! The covers of games that are not in the library: those found on USB drives
//! and those being transferred, and that of the music that plays. The views name
//! them by their address.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use hearth_library::{Library, TransferId, read_cover};
use tracing::{error, warn};

use crate::importer::Finds;
use crate::state::ScanId;

/// Where the views find the cover of the game at `position` in `scan`.
pub fn of_find(scan: ScanId, position: usize) -> String {
    format!("image://cover/drive/{}/{position}", scan.0)
}

/// Where they find that of the recipe at `position` in `scan`.
pub fn of_recipe(scan: ScanId, position: usize) -> String {
    format!("image://cover/recipe/{}/{position}", scan.0)
}

/// Where they find that of a transfer.
pub fn of_transfer(id: TransferId) -> String {
    format!("image://cover/transfer/{id}")
}

/// Where they find that of the music that plays, by its number.
pub fn of_music(number: u32) -> String {
    format!("image://cover/music/{number}")
}

/// The cover of the music that plays, which the app that plays it chose.
#[derive(Clone, Default)]
pub struct MusicCover(Arc<Mutex<Playing>>);

#[derive(Default)]
struct Playing {
    /// What the app calls it, 0 without one.
    revision: u32,
    /// What the views call it: apps count from the same number.
    number: u32,
    image: Vec<u8>,
}

impl MusicCover {
    fn playing(&self) -> MutexGuard<'_, Playing> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether it is the one that the app calls `revision`.
    pub fn is(&self, revision: u32) -> bool {
        self.playing().revision == revision
    }

    /// Its number, 0 without one.
    pub fn number(&self) -> u32 {
        let playing = self.playing();
        if playing.image.is_empty() {
            0
        } else {
            playing.number
        }
    }

    /// Forgets the one of an app that ended.
    pub fn forget(&self) {
        let mut playing = self.playing();
        (playing.revision, playing.image) = (0, Vec::new());
    }

    /// Keeps the picture `image`, which the app calls `revision`; empty without one
    /// that can be shown.
    pub fn keep(&self, revision: u32, image: Vec<u8>) {
        let mut playing = self.playing();
        playing.revision = revision;
        playing.number = playing.number.wrapping_add(1).max(1);
        playing.image = image;
    }

    fn image(&self, number: u32) -> Option<Vec<u8>> {
        let playing = self.playing();
        (playing.number == number).then(|| playing.image.clone())
    }
}

/// Reads the picture of what plays, within the bounds of the covers of games;
/// empty for one that is not shown.
pub fn read_music(cover: OwnedFd) -> Vec<u8> {
    read_cover(File::from(cover)).unwrap_or_else(|error| {
        warn!(%error, "the cover of what plays is not shown");
        Vec::new()
    })
}

#[derive(Clone, Default)]
pub struct Covers {
    finds: Finds,
    music: MusicCover,
    library: Arc<OnceLock<Arc<Library>>>,
}

impl Covers {
    pub fn new(finds: Finds, music: MusicCover) -> Self {
        Self {
            finds,
            music,
            library: Arc::default(),
        }
    }

    /// The library is open: the transfers it keeps have their covers.
    pub fn open(&self, library: Arc<Library>) {
        self.library.get_or_init(|| library);
    }

    /// The image file of the cover `id`, the address without its scheme; empty
    /// without one.
    pub fn file(&self, id: &str) -> Vec<u8> {
        self.read(id).unwrap_or_default()
    }

    fn read(&self, id: &str) -> Option<Vec<u8>> {
        let mut parts = id.split('/');
        match (parts.next()?, parts.next()?) {
            (kind @ ("drive" | "recipe"), scan) => {
                let position = parts.next()?.parse().ok()?;
                let scan = ScanId(scan.parse().ok()?);
                if kind == "drive" {
                    self.finds.cover(scan, position)
                } else {
                    self.finds.recipe_cover(scan, position)
                }
            }
            ("music", number) => self.music.image(number.parse().ok()?),
            ("transfer", id) => self
                .library
                .get()?
                .transfer_cover(id.parse().ok()?)
                .inspect_err(|error| error!(%error, "cannot read the cover of a transfer"))
                .ok()?,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Seek, Write};
    use std::path::Path;

    use hearth_library::{Carrier, DISC_READER, Place, TransferRequest};

    use super::*;

    #[test]
    fn the_cover_of_the_music_is_read_within_bounds() -> Result<(), Box<dyn std::error::Error>> {
        let picture = |bytes: &[u8]| -> io::Result<OwnedFd> {
            let mut file = tempfile::tempfile()?;
            file.write_all(bytes)?;
            file.rewind()?;
            Ok(file.into())
        };
        let png = |width: u8| {
            let mut image = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0".to_vec();
            image.extend([width, 0, 0, 0, 1, 8, 0, 0, 0, 0, 0, 0, 0, 0]);
            image.extend(b"\0\0\0\0IDAT");
            image
        };
        let music = MusicCover::default();
        let covers = Covers::new(Finds::default(), music.clone());
        assert!(music.is(0));
        assert_eq!(music.number(), 0);

        music.keep(1, read_music(picture(&png(1))?));
        let first = music.number();
        assert!(music.is(1));
        assert_eq!(covers.file(&format!("music/{first}")), png(1));

        music.forget();
        assert_eq!(music.number(), 0);
        music.keep(1, read_music(picture(&png(2))?));
        assert_ne!(
            music.number(),
            first,
            "the views keep an image by its number"
        );
        assert!(covers.file(&format!("music/{first}")).is_empty());

        music.keep(2, read_music(picture(b"no picture")?));
        assert!(music.is(2));
        assert_eq!(music.number(), 0, "it is not shown");
        Ok(())
    }

    #[test]
    fn a_transfer_shows_its_cover() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let library = Arc::new(Library::open(
            &dir.path().join("library"),
            &dir.path().join("catalog"),
            Path::new(DISC_READER),
        )?);
        let transfer = library
            .add_transfer(
                &TransferRequest {
                    title: "A game".to_owned(),
                    cover: Some(vec![1, 2, 3]),
                    origin: "A catalogue".to_owned(),
                    subject: String::new(),
                    carrier: Carrier::Network,
                    resumable: true,
                    place: Place::Console,
                    size: 10,
                    room: 10,
                },
                &[],
            )?
            .ok_or("no room")?;
        let address = of_transfer(transfer.id);
        let id = address
            .strip_prefix("image://cover/")
            .ok_or("another scheme")?;
        let covers = Covers::default();
        assert!(covers.file(id).is_empty(), "the library is not open");
        covers.open(library);
        assert_eq!(covers.file(id), [1, 2, 3]);
        assert!(covers.file("drive/1/0").is_empty());
        assert!(covers.file("transfer").is_empty());
        Ok(())
    }
}
