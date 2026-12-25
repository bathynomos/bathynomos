//! The covers of games that are not in the library: those found on USB drives,
//! those being transferred, and those of the games of stores, which come over the network the
//! first time. The views name them by their address.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use hearth_library::{Library, TransferId};
use tracing::error;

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

/// Where they find that at `address`, of a game of the store of the recipe `store`. The address
/// is in hexadecimal: Qt would read it as a part of its own.
pub fn of_store(store: &str, address: &str) -> String {
    let mut id = format!("image://cover/store/{store}/");
    for byte in address.bytes() {
        id += &format!("{byte:02x}");
    }
    id
}

/// Where they find that of a transfer.
pub fn of_transfer(id: TransferId) -> String {
    format!("image://cover/transfer/{id}")
}

#[derive(Clone, Default)]
pub struct Covers {
    finds: Finds,
    library: Arc<OnceLock<Arc<Library>>>,
    is_closing: Arc<AtomicBool>,
}

/// The wish of a view for a cover, which ends when it shows another one or goes.
#[derive(Default)]
pub struct CoverWish(AtomicBool);

impl CoverWish {
    pub fn end(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Covers {
    pub fn new(finds: Finds) -> Self {
        Self {
            finds,
            library: Arc::default(),
            is_closing: Arc::default(),
        }
    }

    /// The library is open: the transfers it keeps have their covers.
    pub fn open(&self, library: Arc<Library>) {
        self.library.get_or_init(|| library);
    }

    /// The console stops: no cover is waited for any more.
    pub fn close(&self) {
        self.is_closing.store(true, Ordering::Relaxed);
    }

    /// The image file of the cover `id`, the address without its scheme; empty
    /// without one, and once `wish` ended.
    pub fn file(&self, id: &str, wish: &CoverWish) -> Vec<u8> {
        let is_stopped =
            || self.is_closing.load(Ordering::Relaxed) || wish.0.load(Ordering::Relaxed);
        if is_stopped() {
            return Vec::new();
        }
        self.read(id, &is_stopped).unwrap_or_default()
    }

    fn read(&self, id: &str, is_stopped: &dyn Fn() -> bool) -> Option<Vec<u8>> {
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
            ("transfer", id) => self
                .library
                .get()?
                .transfer_cover(id.parse().ok()?)
                .inspect_err(|error| error!(%error, "cannot read the cover of a transfer"))
                .ok()?,
            ("store", store) => {
                let address = text_of(parts.next()?)?;
                let library = self.library.get()?;
                library.store_cover(store, &address, is_stopped).ok()?
            }
            _ => None,
        }
    }
}

/// What `digits`, pairs of hexadecimal ones, write.
fn text_of(digits: &str) -> Option<String> {
    let bytes = (0..digits.len()).step_by(2);
    let byte = |at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    String::from_utf8(bytes.map(byte).collect::<Option<_>>()?).ok()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use hearth_library::{Carrier, DISC_READER, Place, TransferRequest};

    use super::*;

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
                    hold: None,
                },
                &[],
            )?
            .ok_or("no room")?;
        let address = of_transfer(transfer.id);
        let id = address
            .strip_prefix("image://cover/")
            .ok_or("another scheme")?;
        let (covers, wish) = (Covers::default(), CoverWish::default());
        assert!(covers.file(id, &wish).is_empty(), "the library is not open");
        covers.open(library);
        assert_eq!(covers.file(id, &wish), [1, 2, 3]);
        assert!(covers.file("drive/1/0", &wish).is_empty());
        assert!(covers.file("transfer", &wish).is_empty());
        wish.end();
        assert!(covers.file(id, &wish).is_empty());
        Ok(())
    }

    #[test]
    fn an_address_comes_back_from_its_digits() {
        let address = "https://example.org/é/a.png?b=c";
        let id = of_store("example-store", address);
        assert_eq!(
            id.rsplit('/').next().and_then(text_of).as_deref(),
            Some(address)
        );
        assert_eq!(text_of("6"), None);
        assert_eq!(text_of("zz"), None);
    }
}
