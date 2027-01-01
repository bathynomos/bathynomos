//! The catalogues that the player added
//! ([ADR 0053](../../../docs/adr/0053-catalogues-for-every-player.md)): what each offers, as
//! its server said the last time.
//!
//! ```text
//! <dir>/added/<sha256 of the address>/address     as the player gave it
//!                                     index.toml  once its server answered
//!                                     recipes/<sha256>.bathynomos-recipe
//! <dir>/incoming/                                 what is being written or downloaded
//! ```
//!
//! BathynomOS checks nothing of what a catalogue offers: https and the SHA-256 of each recipe in
//! the index only tell that it comes from there.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bathynomos_games::PlayerEngineDirs;
use bathynomos_recipe::{INDEX, INDEX_LIMIT, Index, Listed, ListedEngine, Processor, RecipeError};
use tracing::warn;

use crate::fetch::{self, FetchFailed, Fetcher};
use crate::format::RECIPE_EXTENSION;
use crate::kept::remove_dir;
use crate::library::sync_dir;
use crate::player_engines::FoundEngine;
use crate::programs::{FoundRecipe, RecipeOrigin};
use crate::recipe::{FILE_LIMIT, RecipeFileError};
use crate::whole::{digest, hexadecimal, is_recipe, read_whole, write_new};

/// The extension of a file that holds the address of a catalogue, to add it from a drive.
pub const SOURCE_EXTENSION: &str = "bathynomos-source";

const ADDED_DIR: &str = "added";
const INCOMING_DIR: &str = "incoming";
const RECIPES_DIR: &str = "recipes";
const ADDRESS: &str = "address";

/// The place of an index on a server whose address has no path.
const WELL_KNOWN: &str = ".well-known/bathynomos-recipes";

/// The longest part of the name of a server, in ASCII (RFC 1035).
const LABEL_LIMIT: usize = 63;

const HTTPS_PORT: u16 = 443;

/// The address in the file at `path`, which holds nothing else; none when that is not one.
pub(crate) fn read_source(path: &Path) -> io::Result<Option<CatalogueAddress>> {
    let text = match read_whole(path, 2 * CatalogueAddress::LIMIT as u64) {
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => return Ok(None),
        read => read?,
    };
    let text = str::from_utf8(&text).ok();
    // Some editors start a file with a byte order mark.
    let text = text.map(|text| text.trim_start_matches('\u{feff}'));
    Ok(text.and_then(CatalogueAddress::parse))
}

/// Where a catalogue is, as the player gives it: `example.org`, or `example.org/recipes`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct CatalogueAddress(String);

impl CatalogueAddress {
    /// Its most characters, `https://` included: the whole of it shows before the player adds
    /// what is there.
    pub const LIMIT: usize = 100;

    /// Reads what the player typed. `None` when no catalogue can be there: `https` is the only
    /// way to one, and an address is in ASCII, so that no letter passes for another.
    pub fn parse(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        if typed.len() > Self::LIMIT {
            return None;
        }
        let typed = match typed.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
            Some(_) => return None,
            None => typed,
        };
        let (server, path) = typed.split_once('/').unwrap_or((typed, ""));
        let path = path.trim_matches('/');
        // At the top of a server, the index has to be named: the server alone is another place.
        let directory = path.strip_suffix(&format!("/{INDEX}"));
        let path = directory.unwrap_or(path).trim_end_matches('/');
        let (host, port) = match server.split_once(':') {
            Some((host, port)) => (host, Some(port.parse::<NonZeroU16>().ok()?.get())),
            None => (server, None),
        };
        let is_label = |label: &str| {
            let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
            (1..=LABEL_LIMIT).contains(&label.len()) && label.bytes().all(is_allowed)
        };
        let is_name = |name: &str| {
            let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
            !matches!(name, "" | "." | "..") && name.bytes().all(is_allowed)
        };
        // Read again, the address of a directory of that name would be the one above.
        let is_ambiguous = directory.is_some() && path.split('/').next_back() == Some(INDEX);
        if !host.split('.').all(is_label)
            || !path.is_empty() && !path.split('/').all(is_name)
            || is_ambiguous
        {
            return None;
        }
        let mut address = host.to_ascii_lowercase();
        if let Some(port) = port.filter(|port| *port != HTTPS_PORT) {
            address.push_str(&format!(":{port}"));
        }
        if !path.is_empty() {
            address.push_str(&format!("/{path}"));
        }
        Some(Self(address))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The directory of the index on the server.
    fn directory(&self) -> String {
        match self.0.split_once('/') {
            Some((server, INDEX)) => format!("https://{server}"),
            Some(_) => format!("https://{}", self.0),
            None => format!("https://{}/{WELL_KNOWN}", self.0),
        }
    }
}

impl fmt::Display for CatalogueAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A catalogue that the player added.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Catalogue {
    pub address: CatalogueAddress,
    /// What it offers. `None` until its server answered.
    pub index: Option<Index>,
}

/// What a server answered at an address, for the player to add or not.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Answer {
    pub index: Index,
    /// The server that has it, when the one of the address led to another.
    pub other_server: Option<String>,
    text: Vec<u8>,
}

impl Answer {
    /// Reads the `index.toml` that a server gave.
    pub fn new(text: Vec<u8>, other_server: Option<String>) -> Result<Self, CatalogueError> {
        Ok(Self {
            index: read_index(&text)?,
            other_server,
            text,
        })
    }
}

/// Why there is no catalogue at an address, or no recipe of one.
#[derive(Debug, thiserror::Error)]
pub enum CatalogueError {
    /// The console could not read or keep it.
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Fetch(#[from] FetchFailed),
    #[error("{0}")]
    Index(RecipeError),
    #[error("{INDEX} is not UTF-8")]
    Text,
    /// It passes itself off as the list of BathynomOS's own apps.
    #[error("it is not BathynomOS's: {0}")]
    NotBathynomos(String),
    #[error("the recipe cannot be taken: {0:?}")]
    Recipe(RecipeFileError),
    #[error("the recipe is not the one of the index")]
    OtherRecipe,
}

/// The catalogues on the console. Blocks on file I/O, and on the network where it takes a
/// [`Fetcher`]: call it off the UI thread.
pub struct Catalogues {
    dir: PathBuf,
    /// Names what is being written.
    next: AtomicU64,
}

/// A directory for what is being written, deleted once it is done with.
struct Incoming(PathBuf);

impl Drop for Incoming {
    fn drop(&mut self) {
        if let Err(error) = remove_dir(&self.0) {
            warn!(%error, "cannot delete what a catalogue left");
        }
    }
}

impl Catalogues {
    /// The catalogues kept in `dir`, which is created if needed.
    pub fn open(dir: &Path) -> io::Result<Self> {
        remove_dir(&dir.join(INCOMING_DIR))?;
        for name in [ADDED_DIR, INCOMING_DIR] {
            fs::create_dir_all(dir.join(name))?;
        }
        sync_dir(dir)?;
        if let Some(parent) = dir.parent() {
            sync_dir(parent)?;
        }
        let catalogues = Self {
            dir: dir.to_owned(),
            next: AtomicU64::new(0),
        };
        for Catalogue { address, index } in catalogues.all()? {
            if let Err(error) = catalogues.sweep(&address, index.as_ref()) {
                warn!(%error, %address, "cannot delete the recipes that a catalogue left");
            }
        }
        Ok(catalogues)
    }

    /// Deletes the recipes that the catalogue at `address` no longer offers. Those of the
    /// index before stay until the next start: the page of one may be open.
    fn sweep(&self, address: &CatalogueAddress, index: Option<&Index>) -> io::Result<()> {
        let programs = (index.into_iter()).flat_map(|index| &index.recipes);
        let engines = (index.into_iter()).flat_map(|index| &index.engines);
        let offered: BTreeSet<_> = programs
            .map(|program| &program.sha256)
            .chain(engines.map(|engine| &engine.sha256))
            .map(|sha256| OsString::from(recipe_name(sha256)))
            .collect();
        for entry in fs::read_dir(self.place(address).join(RECIPES_DIR))? {
            let entry = entry?;
            if !offered.contains(&entry.file_name()) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// The address of the catalogue in `place`; none when that is not its place, or when it is
    /// damaged.
    fn address_in(&self, place: &Path) -> io::Result<Option<CatalogueAddress>> {
        let address = match fs::read_to_string(place.join(ADDRESS)) {
            Ok(address) => CatalogueAddress::parse(&address),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                ) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        Ok(address.filter(|address| self.place(address) == place))
    }

    /// Those that the player added, by their addresses.
    pub fn all(&self) -> io::Result<Vec<Catalogue>> {
        let mut catalogues = Vec::new();
        for entry in fs::read_dir(self.dir.join(ADDED_DIR))? {
            let place = entry?.path();
            let address = match self.address_in(&place) {
                Ok(Some(address)) => address,
                Ok(None) => {
                    warn!(place = %place.display(), "a catalogue has no address");
                    continue;
                }
                Err(error) => {
                    warn!(%error, place = %place.display(), "cannot read the address of a catalogue");
                    continue;
                }
            };
            let index = self.index(&address);
            catalogues.push(Catalogue { address, index });
        }
        catalogues.sort_by(|one, other| one.address.cmp(&other.address));
        Ok(catalogues)
    }

    /// Asks the server at `address` for its catalogue, which this does not add.
    pub fn ask(
        &self,
        address: &CatalogueAddress,
        fetcher: &dyn Fetcher,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<Answer, CatalogueError> {
        let incoming = self.incoming()?;
        let file = incoming.0.join(INDEX);
        let url = fetch::address_of(&address.directory(), INDEX);
        let origin = fetcher.fetch_index(&url, &file, INDEX_LIMIT, is_stopped)?;
        let text = read_whole(&file, INDEX_LIMIT)?;
        let server = server_of(&origin);
        let other_server = (server != server_of(&url)).then_some(server);
        Answer::new(text, other_server)
    }

    /// Adds the catalogue at `address`, with what its server answered if it was asked. One
    /// that is there already takes the answer.
    pub fn add(&self, address: &CatalogueAddress, answer: Option<&Answer>) -> io::Result<()> {
        let place = self.place(address);
        if self.address_in(&place)?.as_ref() != Some(address) {
            // What a damaged one left.
            remove_dir(&place)?;
            let incoming = self.incoming()?;
            write_new(&incoming.0.join(ADDRESS), address.as_str().as_bytes())?;
            if let Some(answer) = answer {
                write_new(&incoming.0.join(INDEX), &answer.text)?;
            }
            fs::create_dir(incoming.0.join(RECIPES_DIR))?;
            sync_dir(&incoming.0)?;
            fs::rename(&incoming.0, &place)?;
            return sync_dir(&self.dir.join(ADDED_DIR));
        }
        match answer {
            Some(answer) => self.take(address, answer).map(|_| ()),
            None => Ok(()),
        }
    }

    /// Goes by what the server at `address` answered, in place of what it offered before, and
    /// says whether that is another. Nothing changes for a catalogue that was removed.
    pub fn take(&self, address: &CatalogueAddress, answer: &Answer) -> io::Result<bool> {
        let place = self.place(address);
        if !place.try_exists()? || self.index(address).as_ref() == Some(&answer.index) {
            return Ok(false);
        }
        let incoming = self.incoming()?;
        let written = incoming.0.join(INDEX);
        write_new(&written, &answer.text)?;
        fs::rename(written, place.join(INDEX))?;
        sync_dir(&place)?;
        Ok(true)
    }

    /// Forgets the catalogue at `address`. What it installed stays.
    pub fn remove(&self, address: &CatalogueAddress) -> io::Result<()> {
        // In one step, so that no part of it is left to be read.
        let incoming = self.incoming()?;
        match fs::rename(self.place(address), incoming.0.join(ADDED_DIR)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
            Ok(()) => sync_dir(&self.dir.join(ADDED_DIR)),
        }
    }

    /// What installs `listed`, of the catalogue at `address`: the copy of the console, or that
    /// of the server, which is kept. Nothing that it downloads was looked for.
    pub fn recipe(
        &self,
        address: &CatalogueAddress,
        listed: &Listed,
        fetcher: &dyn Fetcher,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<FoundRecipe, CatalogueError> {
        let kept = self.recipe_file(address, listed, fetcher, is_stopped)?;
        let found = FoundRecipe::read(&kept).map_err(CatalogueError::Recipe)?;
        // An index never passes a recipe off as something else.
        if !listed.describes(&found.recipe) || found.recipe.claim_to_be_bathynomos().is_some() {
            return Err(CatalogueError::OtherRecipe);
        }
        Ok(FoundRecipe {
            origin: RecipeOrigin::Catalogue(address.clone()),
            ..found
        })
    }

    /// The same for an engine, to be installed where `dirs` says.
    pub fn engine(
        &self,
        address: &CatalogueAddress,
        listed: &ListedEngine,
        dirs: &PlayerEngineDirs,
        fetcher: &dyn Fetcher,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<FoundEngine, CatalogueError> {
        let kept = self.recipe_file(address, listed, fetcher, is_stopped)?;
        let found = FoundEngine::read_recipe(kept, dirs).map_err(CatalogueError::Recipe)?;
        let recipe = found.recipe.as_ref().map(|found| &found.recipe);
        if !recipe.is_some_and(|recipe| listed.describes(recipe)) {
            return Err(CatalogueError::OtherRecipe);
        }
        Ok(found)
    }

    /// The file of `listed` that the console keeps, from the server if it lacks it.
    fn recipe_file<K>(
        &self,
        address: &CatalogueAddress,
        listed: &Listed<K>,
        fetcher: &dyn Fetcher,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<PathBuf, CatalogueError> {
        let recipes = self.place(address).join(RECIPES_DIR);
        let kept = recipes.join(recipe_name(&listed.sha256));
        if !is_recipe(&kept, &listed.sha256) {
            let incoming = self.incoming()?;
            let file = incoming.0.join(RECIPES_DIR);
            let url = fetch::address_of(&address.directory(), &listed.file);
            let limit = listed.size.min(FILE_LIMIT);
            fetcher.fetch(&url, &file, limit, &mut |_| {}, is_stopped)?;
            let recipe = read_whole(&file, FILE_LIMIT)?;
            if digest(&recipe) != listed.sha256 {
                return Err(CatalogueError::OtherRecipe);
            }
            fs::File::open(&file)?.sync_all()?;
            fs::rename(file, &kept)?;
            sync_dir(&recipes)?;
        }
        Ok(kept)
    }

    /// What the catalogue at `address` offered the last time its server answered.
    fn index(&self, address: &CatalogueAddress) -> Option<Index> {
        let path = self.place(address).join(INDEX);
        let read = match read_whole(&path, INDEX_LIMIT) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            read => read,
        };
        // Its server answers again the next time.
        read.map_err(CatalogueError::Io)
            .and_then(|text| read_index(&text))
            .inspect_err(|error| warn!(%address, %error, "cannot read a catalogue"))
            .ok()
    }

    fn place(&self, address: &CatalogueAddress) -> PathBuf {
        let name = hexadecimal(&digest(address.as_str().as_bytes()));
        self.dir.join(ADDED_DIR).join(name)
    }

    fn incoming(&self) -> io::Result<Incoming> {
        let name = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        let path = self.dir.join(INCOMING_DIR).join(name);
        fs::create_dir(&path)?;
        Ok(Incoming(path))
    }
}

/// The server in an address, with its port if it says one.
fn server_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // A redirection may bring a name and a password.
    let server = server.rsplit('@').next().unwrap_or_default();
    server.to_ascii_lowercase()
}

fn recipe_name(sha256: &[u8; 32]) -> String {
    format!("{}.{RECIPE_EXTENSION}", hexadecimal(sha256))
}

fn read_index(text: &[u8]) -> Result<Index, CatalogueError> {
    let text = str::from_utf8(text).map_err(|_| CatalogueError::Text)?;
    let index = Index::parse(text).map_err(|error| match error {
        RecipeError::NotBathynomos(why) => CatalogueError::NotBathynomos(why),
        error => CatalogueError::Index(error),
    })?;
    match index.number {
        Some(_) => Err(CatalogueError::NotBathynomos(format!(
            "{INDEX} has a number"
        ))),
        // What the console cannot run is not offered.
        None => Ok(index.on(Processor::HERE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_as_players_type_it() {
        let directory = |typed: &str| {
            let address = CatalogueAddress::parse(typed)?;
            let again = CatalogueAddress::parse(address.as_str());
            assert_eq!(again.as_ref(), Some(&address));
            Some((address.to_string(), address.directory()))
        };
        for typed in ["example.org", " https://Example.org/ ", "example.org:443"] {
            let short = (
                "example.org",
                "https://example.org/.well-known/bathynomos-recipes",
            );
            let short = (short.0.to_owned(), short.1.to_owned());
            assert_eq!(directory(typed), Some(short), "{typed}");
        }
        for typed in [
            "nas:8443/Our/recipes",
            "https://nas:8443/Our/recipes/index.toml",
        ] {
            let long = "nas:8443/Our/recipes";
            let long = (long.to_owned(), format!("https://{long}"));
            assert_eq!(directory(typed), Some(long), "{typed}");
        }
        let top = "example.org/index.toml";
        let top = (top.to_owned(), "https://example.org".to_owned());
        assert_eq!(directory("HTTPS://example.org/index.toml"), Some(top));
        let label = "a".repeat(LABEL_LIMIT);
        assert!(directory(&format!("{label}.org")).is_some());
        for typed in [
            &format!("a{label}.org"),
            &format!("example.org/{}", "a".repeat(CatalogueAddress::LIMIT)),
            "",
            "http://example.org",
            "ftp://example.org",
            "example..org",
            "example.org:port",
            "example.org:0",
            "example.org/index.toml/index.toml",
            "example.org/a/index.toml//index.toml",
            "player@example.org",
            "example.org/a/../b",
            "example.org/a?b=c",
            "example.org/a b",
            "ex\u{e4}mple.org",
        ] {
            assert_eq!(CatalogueAddress::parse(typed), None, "{typed}");
        }
    }
}
