//! The list of BathynomOS's own apps ([ADR 0052](../../../docs/adr/0052-bathynomos-own-apps.md)):
//! which one the console goes by, and which recipes are in it.
//!
//! The image ships a list. A newer one, from the network or a drive, is kept, with those of
//! its recipes that the console came across:
//!
//! ```text
//! <dir>/lists/<number>/index.toml      a list, with its signature beside it
//! <dir>/recipes/<sha256>.bathynomos-recipe  a recipe of that list
//! <dir>/incoming/                      what is being checked
//! <dir>/online/                        what is being downloaded
//! ```
//!
//! A list is only ever read once its signature is good, and the console never goes back to
//! one with a lower number: a kept list is deleted for a newer one, never for a check that
//! fails.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use bathynomos_recipe::{INDEX, INDEX_LIMIT, Index, Listed, Processor, RecipeError};
use tracing::{info, warn};

use crate::fetch::{self, FetchFailed, Fetcher};
use crate::format::RECIPE_EXTENSION;
use crate::kept::remove_dir;
use crate::library::{lock, sync_dir};
use crate::programs::{FoundRecipe, Offer};
use crate::recipe::FILE_LIMIT;
use crate::whole::{digest, hexadecimal, is_recipe, read_whole, write_new};

/// The detached signature of the list, beside it.
const SIGNATURE: &str = "index.toml.gpg";
/// Enough for a signature by a key of any kind; more could unpack to gigabytes, which the
/// check would read.
const SIGNATURE_LIMIT: u64 = 1024;

/// Beside the list that the image ships: the `https` address of the directory where a newer
/// one is, without which nothing is looked for online.
const ADDRESS: &str = "address";

const LISTS_DIR: &str = "lists";
const RECIPES_DIR: &str = "recipes";
const INCOMING_DIR: &str = "incoming";
const ONLINE_DIR: &str = "online";

/// Why a list is not one of BathynomOS's.
#[derive(Debug, thiserror::Error)]
pub enum ListError {
    /// The console could not check the list, or keep it.
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("it cannot be read where it is: {0}")]
    Unreadable(io::Error),
    #[error("the signature is not good: {0}")]
    Signature(String),
    #[error("{0}")]
    Index(#[from] RecipeError),
    #[error("{INDEX} is not UTF-8")]
    Text,
    #[error("{INDEX} has no number")]
    NoNumber,
}

/// Why the console did not learn whether there is a newer list online.
#[derive(Debug, thiserror::Error)]
pub enum LookError {
    #[error("the list was not downloaded: {0}")]
    Fetch(#[from] FetchFailed),
    #[error("{0}")]
    List(#[from] ListError),
    #[error("another look is under way, and is made again if it fails")]
    UnderWay,
}

/// What a recipe from elsewhere is to the list of BathynomOS's own apps.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Standing {
    /// The one that the list has, and its copy on the console, which nothing changes but a
    /// newer list without it, which deletes it.
    Listed(PathBuf),
    /// BathynomOS's, but the list has another in its place, or none any more.
    Outdated,
    NotBathynomos,
}

/// A list whose signature is good.
#[derive(Clone)]
struct List {
    number: u64,
    apps: Vec<Listed>,
}

impl List {
    fn has(&self, sha256: &[u8; 32]) -> bool {
        self.apps.iter().any(|app| app.sha256 == *sha256)
    }

    /// Whether `found` is the recipe of an app of the list, and what the list says it is.
    fn offers(&self, found: &FoundRecipe) -> bool {
        let recipe = &found.recipe;
        self.apps
            .iter()
            .any(|app| app.sha256 == found.digest && app.describes(recipe))
    }
}

/// BathynomOS's own apps, by the newest list the console has seen. Blocks on file I/O and on the
/// check of signatures: call it off the UI thread.
pub struct BathynomosApps {
    keyring: PathBuf,
    /// The directory of the image with its list and the recipes in it.
    shipped: PathBuf,
    shipped_apps: Vec<Listed>,
    address: Option<String>,
    dir: PathBuf,
    list: List,
}

impl BathynomosApps {
    /// Opens the list in the directory `shipped` of the image, or a newer one kept in `dir`,
    /// which is created if needed. `keyring` holds the keys that sign lists. `None` when the
    /// image has no list: it then offers no app, whatever was kept.
    pub fn open(shipped: &Path, keyring: &Path, dir: &Path) -> Result<Option<Self>, ListError> {
        if !shipped.join(INDEX).try_exists()? {
            return Ok(None);
        }
        let shipped_list = read_list(shipped, keyring)?;
        let mut apps = Self {
            keyring: keyring.to_owned(),
            shipped: shipped.to_owned(),
            shipped_apps: shipped_list.apps.clone(),
            address: read_address(shipped)?,
            dir: dir.to_owned(),
            list: shipped_list,
        };
        for name in [LISTS_DIR, RECIPES_DIR] {
            fs::create_dir_all(dir.join(name))?;
        }
        sync_dir(dir)?;
        if let Some(parent) = dir.parent() {
            sync_dir(parent)?;
        }
        let mut are_read = true;
        for (_, path) in apps.kept_lists()? {
            match read_list(&path, keyring) {
                Ok(list) if list.number > apps.list.number => apps.list = list,
                Ok(_) => {}
                // The next start may do better.
                Err(ListError::Io(error)) => return Err(error.into()),
                // One of a key that the image no longer has, for instance.
                Err(error) => {
                    are_read = false;
                    warn!(list = %path.display(), %error, "a kept list is left out");
                }
            }
        }
        // The recipes may be those of the list left out.
        if are_read {
            apps.clear_others();
        }
        Ok(Some(apps))
    }

    /// The apps in the list, in its order.
    pub fn apps(&self) -> &[Listed] {
        &self.list.apps
    }

    /// The recipe of an app of the list, if the console has it whole. Reads all of it.
    pub fn recipe(&self, app: &Listed) -> Option<PathBuf> {
        let kept = self.kept_recipe(&app.sha256);
        if is_recipe(&kept, &app.sha256) {
            return Some(kept);
        }
        let shipped = self
            .shipped_apps
            .iter()
            .find(|shipped| shipped.sha256 == app.sha256)?;
        Some(self.shipped.join(&shipped.file)).filter(|path| path.exists())
    }

    /// What installs each app of the list whose recipe the console has and takes. Nothing
    /// that they download was looked for.
    pub(crate) fn found(&self) -> Vec<FoundRecipe> {
        let read = |app: &Listed| {
            FoundRecipe::read(&self.recipe(app)?)
                .inspect_err(
                    |error| warn!(app = app.id, %error, "cannot take a recipe of BathynomOS's"),
                )
                .ok()
                .filter(|found| self.offers(found))
        };
        self.apps().iter().filter_map(read).collect()
    }

    /// Whether `found` is the recipe of an app of the list, and what the list says it is.
    pub(crate) fn offers(&self, found: &FoundRecipe) -> bool {
        self.list.offers(found)
    }

    pub(crate) fn offer_of(&self, found: &FoundRecipe) -> Offer {
        if self.offers(found) {
            Offer::Current
        } else if self.apps().iter().any(|app| app.id == found.recipe.id) {
            Offer::Outdated
        } else {
            Offer::Withdrawn
        }
    }

    /// Goes by the list in `directory` from now on, if it is newer. Keeps the recipes beside
    /// it that are in the list the console goes by. Says whether any of this changed something.
    pub fn take_list(&mut self, directory: &Path) -> Result<bool, ListError> {
        let mut has_changed = self.check_list(directory)?.1;
        for app in &self.list.apps {
            if self.recipe(app).is_some() {
                continue;
            }
            // One that is not there, or is another, can still come from elsewhere.
            if let Ok(recipe) = read_whole(&directory.join(&app.file), FILE_LIMIT)
                && digest(&recipe) == app.sha256
            {
                match self.keep_recipe(&recipe, &app.sha256) {
                    Ok(_) => has_changed = true,
                    // The list holds without it.
                    Err(error) => warn!(app = app.id, %error, "cannot keep a recipe"),
                }
            }
        }
        Ok(has_changed)
    }

    /// Looks for a newer list at the address that the image gives, and for the recipes that
    /// the console lacks, and says whether it found any. The newer list is gone by once its
    /// recipes are there: those that the server does not give are tried again the next time.
    /// The apps stay free during the downloads. One look at a time.
    pub fn look_online(
        apps: &Mutex<Self>,
        fetcher: &dyn Fetcher,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<bool, LookError> {
        let (address, online) = {
            let apps = lock(apps);
            (apps.address.clone(), apps.dir.join(ONLINE_DIR))
        };
        let Some(address) = address else {
            return Ok(false);
        };
        let looked = Self::look_from(apps, &address, fetcher, is_stopped, &online);
        if let Err(error) = remove_dir(&online) {
            warn!(%error, "cannot delete what was downloaded");
        }
        looked
    }

    /// Looks for a newer list with the directory `online` for what is downloaded.
    fn look_from(
        apps: &Mutex<Self>,
        address: &str,
        fetcher: &dyn Fetcher,
        is_stopped: &dyn Fn() -> bool,
        online: &Path,
    ) -> Result<bool, LookError> {
        remove_dir(online)
            .and_then(|()| fs::create_dir(online))
            .map_err(ListError::Io)?;
        for (name, limit) in [(INDEX, INDEX_LIMIT), (SIGNATURE, SIGNATURE_LIMIT)] {
            let url = fetch::address_of(address, name);
            fetcher.fetch(&url, &online.join(name), limit, &mut |_| {}, is_stopped)?;
        }
        let lacking: Vec<_> = {
            let apps = lock(apps);
            let list = read_list(online, &apps.keyring)?;
            let is_newer = list.number > apps.list.number;
            let list = if is_newer { &list } else { &apps.list };
            let lacking = list.apps.iter().filter(|app| apps.recipe(app).is_none());
            lacking.cloned().collect()
        };
        for app in &lacking {
            let file = online.join(&app.file);
            if let Some(directory) = file.parent() {
                fs::create_dir_all(directory).map_err(ListError::Io)?;
            }
            let url = fetch::address_of(address, &app.file);
            let limit = app.size.min(FILE_LIMIT);
            match fetcher.fetch(&url, &file, limit, &mut |_| {}, is_stopped) {
                Err(error @ (FetchFailed::Stopped | FetchFailed::Unreachable)) => {
                    return Err(error.into());
                }
                Err(error) => warn!(app = app.id, %error, "a recipe was not downloaded"),
                Ok(()) => {}
            }
        }
        Ok(lock(apps).take_list(online)?)
    }

    /// What the recipe file at `path` is to the list, or to a newer one beside it, which the
    /// console then goes by. A recipe of the list is kept.
    pub fn look_at(&mut self, path: &Path) -> Result<Standing, ListError> {
        let recipe = read_whole(path, FILE_LIMIT).map_err(ListError::Unreadable)?;
        let sha256 = digest(&recipe);
        let mut is_bathynomos =
            self.list.has(&sha256) || self.shipped_apps.iter().any(|app| app.sha256 == sha256);
        match self.check_list(path.parent().unwrap_or(Path::new(""))) {
            Ok((beside, _)) => is_bathynomos |= beside.has(&sha256),
            Err(ListError::Io(error)) => return Err(error.into()),
            // Most recipes have none, or that of another publisher.
            Err(error) => {
                info!(recipe = %path.display(), %error, "no list of BathynomOS's beside it");
            }
        }
        if self.list.has(&sha256) {
            Ok(Standing::Listed(self.keep_recipe(&recipe, &sha256)?))
        } else if is_bathynomos {
            Ok(Standing::Outdated)
        } else {
            Ok(Standing::NotBathynomos)
        }
    }

    /// Reads the list in `directory`, and goes by it from now on if it is newer, which it says
    /// too. What is checked is a copy, which is what is kept.
    fn check_list(&mut self, directory: &Path) -> Result<(List, bool), ListError> {
        let read =
            |name, limit| read_whole(&directory.join(name), limit).map_err(ListError::Unreadable);
        let (index, signature) = (read(INDEX, INDEX_LIMIT)?, read(SIGNATURE, SIGNATURE_LIMIT)?);
        let incoming = self.empty_incoming()?;
        write_new(&incoming.join(INDEX), &index)?;
        write_new(&incoming.join(SIGNATURE), &signature)?;
        let list = read_list(&incoming, &self.keyring)?;
        if list.number <= self.list.number {
            return Ok((list, false));
        }
        sync_dir(&incoming)?;
        let lists = self.dir.join(LISTS_DIR);
        let kept = lists.join(list.number.to_string());
        // One that could not be checked when the console started.
        remove_dir(&kept)?;
        fs::rename(incoming, kept)?;
        self.list = list.clone();
        if let Err(error) = sync_dir(&lists) {
            warn!(%error, "a power cut may lose the newer list");
        }
        info!(number = list.number, "a newer list of BathynomOS's apps");
        self.clear_others();
        Ok((list, true))
    }

    fn keep_recipe(&self, recipe: &[u8], sha256: &[u8; 32]) -> io::Result<PathBuf> {
        let kept = self.kept_recipe(sha256);
        if !is_recipe(&kept, sha256) {
            let incoming = self.empty_incoming()?.join("recipe");
            write_new(&incoming, recipe)?;
            fs::rename(incoming, &kept)?;
            sync_dir(&self.dir.join(RECIPES_DIR))?;
        }
        Ok(kept)
    }

    fn kept_recipe(&self, sha256: &[u8; 32]) -> PathBuf {
        let name = format!("{}.{RECIPE_EXTENSION}", hexadecimal(sha256));
        self.dir.join(RECIPES_DIR).join(name)
    }

    fn empty_incoming(&self) -> io::Result<PathBuf> {
        let incoming = self.dir.join(INCOMING_DIR);
        remove_dir(&incoming)?;
        fs::create_dir(&incoming)?;
        Ok(incoming)
    }

    /// The lists on the console, by their numbers.
    fn kept_lists(&self) -> io::Result<Vec<(u64, PathBuf)>> {
        let mut lists = Vec::new();
        for entry in fs::read_dir(self.dir.join(LISTS_DIR))? {
            let entry = entry?;
            let number = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok());
            lists.extend(number.map(|number| (number, entry.path())));
        }
        Ok(lists)
    }

    /// Deletes what the console no longer needs: older lists, and the recipes that are not in
    /// the one it goes by. What cannot be deleted only takes room.
    fn clear_others(&self) {
        if let Err(error) = self.try_clear_others() {
            warn!(%error, "cannot delete older lists of BathynomOS's apps");
        }
    }

    fn try_clear_others(&self) -> io::Result<()> {
        for (number, path) in self.kept_lists()? {
            if number < self.list.number {
                remove_dir(&path)?;
            }
        }
        let recipes: Vec<_> = self
            .list
            .apps
            .iter()
            .map(|app| self.kept_recipe(&app.sha256))
            .collect();
        for entry in fs::read_dir(self.dir.join(RECIPES_DIR))? {
            let path = entry?.path();
            if !recipes.contains(&path) {
                fs::remove_file(path)?;
            }
        }
        remove_dir(&self.dir.join(INCOMING_DIR))
    }
}

/// Reads the list in `directory`, which nothing changes meanwhile, if its signature is by a
/// key in `keyring`.
fn read_list(directory: &Path, keyring: &Path) -> Result<List, ListError> {
    let index = directory.join(INDEX);
    let check = Command::new("gpgv")
        // It needs none, and would look for one of the user's.
        .args(["--homedir", "/nonexistent"])
        // The clock of a console may be behind the day its key was made.
        .args(["--ignore-time-conflict", "--keyring"])
        .arg(std::path::absolute(keyring)?)
        .arg("--")
        .args([&directory.join(SIGNATURE), &index])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| io::Error::other(format!("gpgv: {error}")))?;
    if !check.status.success() {
        let said = String::from_utf8_lossy(&check.stderr).trim().to_owned();
        return Err(match check.status.code() {
            Some(_) => ListError::Signature(said),
            None => io::Error::other(format!("gpgv: {}", check.status)).into(),
        });
    }
    let text = String::from_utf8(read_whole(&index, INDEX_LIMIT)?).map_err(|_| ListError::Text)?;
    let index = Index::parse(&text)?.on(Processor::HERE);
    Ok(List {
        number: index.number.ok_or(ListError::NoNumber)?,
        apps: index.recipes,
    })
}

fn read_address(shipped: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(shipped.join(ADDRESS)) {
        Ok(address) => Ok(Some(address.trim_end().to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
