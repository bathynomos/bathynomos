//! What the console keeps of the account that is signed in at a store, so that its page shows
//! without the network:
//!
//! ```text
//! <data>/stores/<id of its program>/account.json  the account, and the profile that signed in
//! <data>/stores/<id of its program>/games.json    its games, as the store last listed them
//! <data>/stores/<id of its program>/covers/       their covers, by the SHA-256 of the address
//! ```
//!
//! The covers come when they are asked for. An empty file stands for one that the store does
//! not have, or that is no cover.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use hearth_games::{GameId, Pace, ProfileId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::{StoreAccount, StoreError, StoreGame};
use crate::cover::{ArtFormat, COVER_LIMIT};
use crate::fetch::FetchFailed;
use crate::library::{Library, Result, remove_tree};
use crate::saves::entries;
use crate::whole::{digest, hexadecimal, read_whole, write_new};

const ACCOUNT_FILE: &str = "account.json";
const GAMES_FILE: &str = "games.json";
const COVERS_DIR: &str = "covers";

/// Tells the covers that come at the same time apart, in the names of their directories.
static COVERS_COMING: AtomicU64 = AtomicU64::new(0);

/// Largest file that the console keeps of an account: a list, which an answer holds.
const FILE_LIMIT: u64 = 32 * 1024 * 1024;

/// An account that is signed in, and by whom.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SignedIn {
    pub account: StoreAccount,
    /// The profile that signed in, which the online part of the games serves.
    pub profile: ProfileId,
}

#[derive(Serialize, Deserialize)]
struct KeptAccount {
    #[serde(flatten)]
    account: StoreAccount,
    profile: String,
}

/// The directory of a store and what is in it.
struct Kept(PathBuf);

impl Kept {
    /// What the file `name` holds; `None` without one that can be read.
    fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        match read_whole(&self.0.join(name), FILE_LIMIT) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .inspect_err(|error| warn!(name, %error, "cannot read what is kept of an account"))
                .ok(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                warn!(name, %error, "cannot read what is kept of an account");
                None
            }
        }
    }

    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let incoming = self.0.join(format!("{name}.incoming"));
        remove_file(&incoming)?;
        write_new(&incoming, &serde_json::to_vec(value)?)?;
        fs::rename(incoming, self.0.join(name))
    }

    /// Forgets the account, its session apart.
    fn forget(&self) -> io::Result<()> {
        // Without the account, the rest is nobody's.
        remove_file(&self.0.join(ACCOUNT_FILE))?;
        remove_file(&self.0.join(GAMES_FILE))?;
        match remove_tree(&self.0.join(COVERS_DIR)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn cover(&self, address: &str) -> PathBuf {
        let name = hexadecimal(&digest(address.as_bytes()));
        self.0.join(COVERS_DIR).join(name)
    }

    /// Deletes the covers of games that are not in `games`.
    fn tidy_covers(&self, games: &[StoreGame]) -> io::Result<()> {
        let addresses = games.iter().filter_map(|game| game.cover.as_deref());
        let kept: HashSet<_> = addresses.map(|address| self.cover(address)).collect();
        let covers = match fs::read_dir(self.0.join(COVERS_DIR)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            covers => covers?,
        };
        for entry in covers {
            let entry = entry?;
            // The directories are those of covers that come.
            if entry.file_type()?.is_file() && !kept.contains(&entry.path()) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Deletes the covers that were still coming to the store in `directory` when the console
/// stopped.
pub(super) fn clear_covers(directory: &Path) -> io::Result<()> {
    let covers = match fs::read_dir(directory.join(COVERS_DIR)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        covers => covers?,
    };
    for entry in covers {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_tree(&entry.path())?;
        }
    }
    Ok(())
}

impl Library {
    fn kept_of(&self, store: &str) -> Kept {
        let program = GameId::of_recipe(store);
        Kept(self.stores_dir.join(program.to_string()))
    }

    /// Signs in at the store of the recipe `store` with what its page gave, for `profile`.
    /// Blocks until it answered, as all that asks a store: call it off the UI thread.
    pub fn sign_in_store(
        &self,
        store: &str,
        code: &str,
        profile: ProfileId,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<SignedIn, StoreError> {
        let kept = self.kept_of(store);
        let store = self.store(store)?.ok_or(StoreError::Missing)?;
        let account = store.sign_in(code, language, pace)?;
        let before = kept.read::<KeptAccount>(ACCOUNT_FILE);
        if before.is_none_or(|before| before.account.id != account.id) {
            kept.forget()?;
        }
        let signed_in = KeptAccount {
            account,
            profile: profile.to_string(),
        };
        kept.write(ACCOUNT_FILE, &signed_in)?;
        Ok(SignedIn {
            account: signed_in.account,
            profile,
        })
    }

    /// Gives the accounts of the profile `old` to `new`, the same player under another id.
    pub(crate) fn move_store_accounts(&self, old: &ProfileId, new: &ProfileId) -> io::Result<()> {
        for entry in entries(&self.stores_dir)? {
            let kept = Kept(entry.path());
            let Some(account) = kept.read::<KeptAccount>(ACCOUNT_FILE) else {
                continue;
            };
            if account.profile == old.to_string() {
                let profile = new.to_string();
                kept.write(ACCOUNT_FILE, &KeptAccount { profile, ..account })?;
            }
        }
        Ok(())
    }

    /// Signs out of the store of the recipe `store`. Its games that are on the console stay.
    pub fn sign_out_store(
        &self,
        store: &str,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<(), StoreError> {
        let kept = self.kept_of(store);
        let store = self.store(store)?.ok_or(StoreError::Missing)?;
        store.sign_out(language, pace)?;
        kept.forget()?;
        Ok(())
    }

    /// The account at the store of the recipe `store`, whose session may have ended since.
    pub fn store_account(&self, store: &str) -> Option<SignedIn> {
        let kept: KeptAccount = self.kept_of(store).read(ACCOUNT_FILE)?;
        Some(SignedIn {
            account: kept.account,
            profile: kept.profile.parse().ok()?,
        })
    }

    /// The games of that account, as the store last listed them; `None` before it did.
    pub fn known_store_games(&self, store: &str) -> Option<Vec<StoreGame>> {
        self.kept_of(store).read(GAMES_FILE)
    }

    /// Asks the store of the recipe `store` for the games of the account.
    pub fn list_store(
        &self,
        store: &str,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<Vec<StoreGame>, StoreError> {
        let games = self.games()?;
        let here = games.iter().filter_map(|game| game.store.as_ref());
        let here: Vec<_> = here
            .filter(|of| of.game.store == store)
            .map(|of| of.game.game.as_str())
            .collect();
        let kept = self.kept_of(store);
        let store = self.store(store)?.ok_or(StoreError::Missing)?;
        let games = store.games(&here, language, pace)?;
        kept.write(GAMES_FILE, &games)?;
        kept.tidy_covers(&games)?;
        Ok(games)
    }

    /// The cover at `address`, that of a game of the store of the recipe `store`, downloaded
    /// the first time; `None` when the store has none that can be shown.
    pub fn store_cover(
        &self,
        store: &str,
        address: &str,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<u8>>, FetchFailed> {
        let failed = |error: io::Error| {
            warn!(%error, "cannot keep the cover of a game of a store");
            FetchFailed::Failed
        };
        let cover = self.kept_of(store).cover(address);
        match read_whole(&cover, COVER_LIMIT) {
            Ok(image) => return Ok(Some(image).filter(|image| !image.is_empty())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(failed(error)),
        }
        let fetcher = self.fetcher.as_ref().ok_or(FetchFailed::Failed)?;
        // What downloads a file can write in the whole of its directory.
        let number = COVERS_COMING.fetch_add(1, Ordering::Relaxed);
        let incoming = cover.with_extension(number.to_string());
        fs::create_dir_all(&incoming).map_err(failed)?;
        let file = incoming.join("cover");
        let fetched = fetcher.fetch(address, &file, COVER_LIMIT, &mut |_| {}, is_stopped);
        let image = match fetched {
            Ok(()) => read_whole(&file, COVER_LIMIT).map(Some).map_err(failed),
            Err(FetchFailed::NotGiven) => Ok(None),
            Err(error) => Err(error),
        };
        let kept = image.and_then(|image| {
            let image = image.filter(|image| ArtFormat::of(image).is_some());
            remove_file(&file).map_err(failed)?;
            write_new(&file, image.as_deref().unwrap_or_default()).map_err(failed)?;
            fs::rename(&file, &cover).map_err(failed)?;
            Ok(image)
        });
        remove_tree(&incoming).map_err(failed)?;
        kept
    }
}
