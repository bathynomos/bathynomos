//! What the app keeps between two starts: the settings of the player and their plugins.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, TryLockError};
use std::time::Duration;

use bathynomos_prepare::Interrupt;
use bathynomos_prepare::plugin::{Plugin, Plugins, StoreError};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use tracing::{error, warn};

const SETTINGS: &str = "settings.json";

/// How often plugins that are being replaced are looked at.
const PAUSE: Duration = Duration::from_millis(50);

static HOME: OnceLock<Result<Home, Closed>> = OnceLock::new();

/// What the player chose.
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Shows plugins, and uses them.
    pub developer: bool,
    /// The ids of the plugins that are turned off.
    pub off: BTreeSet<String>,
    /// Whether covers can come from SteamGridDB, with the player's own key.
    pub covers: bool,
    pub cover_key: String,
    /// Where plugins come from, beside the files of the player.
    pub repositories: Vec<Repository>,
    /// By the id of a plugin, where it comes from. One that the player added from a file has none.
    pub origins: BTreeMap<String, Origin>,
}

/// A repository of plugins that the player added.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Repository {
    pub address: String,
    pub name: String,
    /// Whether it asks for a key, which the system keeps.
    pub private: bool,
    /// Whether its plugins are updated when the app opens.
    pub automatic: bool,
}

/// Where a plugin comes from.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Origin {
    /// The address of the repository.
    pub repository: String,
    /// That of the archive.
    pub sha256: String,
}

/// A plugin that a repository publishes.
pub struct Published<'a> {
    pub id: &'a str,
    pub origin: Origin,
    /// For an update, what it is made to replace, and nothing else.
    pub replaces: Option<Origin>,
}

/// The folder of the app.
pub struct Home {
    folder: PathBuf,
    settings: Mutex<Settings>,
    plugins: Plugins,
    /// Read while plugins work, and written while one is replaced.
    plugins_at_work: RwLock<()>,
    /// Held as long as the app runs.
    _lock: File,
}

/// Why the app runs without its folder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Closed {
    /// Another window of the app has it: what both would write there would be lost.
    Elsewhere,
    Failed,
}

/// That of this player, once [`open`] opened it.
pub fn home() -> Option<&'static Home> {
    HOME.get()?.as_ref().ok()
}

/// Why there is none.
pub fn closed() -> Option<Closed> {
    HOME.get()?.as_ref().err().copied()
}

/// Opens the folder of the app.
pub fn open() {
    let opened = place()
        .ok_or_else(|| io::ErrorKind::NotFound.into())
        .and_then(|folder| Home::open(&folder));
    let home = match opened {
        Ok(Some(home)) => Ok(home),
        Ok(None) => Err(Closed::Elsewhere),
        Err(error) => {
            warn!(%error, "the folder of the app cannot be opened");
            Err(Closed::Failed)
        }
    };
    // Only the start of the app opens it.
    let _ = HOME.set(home);
}

/// Where programs of this system keep what is theirs.
fn place() -> Option<PathBuf> {
    let named = |name: &str| {
        let path = env::var_os(name).filter(|path: &OsString| Path::new(path).is_absolute());
        path.map(PathBuf::from)
    };
    if cfg!(windows) {
        return Some(named("LOCALAPPDATA")?.join("BathynomOS"));
    }
    if cfg!(target_os = "macos") {
        return Some(env::home_dir()?.join("Library/Application Support/BathynomOS"));
    }
    let data = named("XDG_DATA_HOME").or_else(|| Some(env::home_dir()?.join(".local/share")))?;
    Some(data.join("bathynomos-companion"))
}

impl Home {
    /// `None` when another program has it open.
    fn open(folder: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(folder)?;
        let lock = File::create(folder.join("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
        let home = Self {
            settings: Mutex::new(read(&folder.join(SETTINGS))),
            plugins: Plugins::open(&folder.join("plugins"))?,
            plugins_at_work: RwLock::default(),
            folder: folder.to_owned(),
            _lock: lock,
        };
        // What plugins were doing when the computer lost power.
        match fs::remove_dir_all(home.work()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                warn!(%error, "what is left of some work stays");
            }
            _ => {}
        }
        fs::create_dir_all(home.work())?;
        Ok(Some(home))
    }

    /// Where plugins work.
    pub fn work(&self) -> PathBuf {
        self.folder.join("work")
    }

    pub fn plugins(&self) -> &Plugins {
        &self.plugins
    }

    /// Keeps the plugins as they are until what it returns is dropped. Waits while one is being
    /// replaced, unless the player stops.
    pub fn hold_plugins(&self, interrupt: &Interrupt) -> Option<RwLockReadGuard<'_, ()>> {
        loop {
            match self.plugins_at_work.try_read() {
                Ok(held) => return Some(held),
                Err(TryLockError::Poisoned(held)) => return Some(held.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    if interrupt.wait(PAUSE).is_some() {
                        return None;
                    }
                }
            }
        }
    }

    /// Adds the plugin in `archive`, once no plugin works. An update whose plugin the player
    /// removed or replaced meanwhile has nothing to do.
    pub fn add_plugin(
        &self,
        archive: &Path,
        published: Option<Published<'_>>,
        interrupt: &Interrupt,
    ) -> Result<(), StoreError> {
        let changing = self.plugins_at_work.write();
        let _changing = changing.unwrap_or_else(PoisonError::into_inner);
        let id = published.as_ref().map(|published| published.id);
        if let Some(published) = &published
            && published.replaces.is_some()
            && published.replaces.as_ref() != self.held().origins.get(published.id)
        {
            return Ok(());
        }
        let id = self.plugins.add(archive, id, interrupt)?.manifest.id;
        let kept = self.change(|settings| {
            match published {
                Some(published) => settings.origins.insert(id, published.origin),
                None => settings.origins.remove(&id),
            };
        });
        if let Err(error) = kept {
            error!(%error, "where a plugin comes from is not kept");
        }
        Ok(())
    }

    /// The plugins that are used: none outside developer mode.
    pub fn used_plugins(&self) -> Vec<Plugin> {
        let settings = self.settings();
        if !settings.developer {
            return Vec::new();
        }
        let mut plugins = self.plugins.list().unwrap_or_else(|error| {
            warn!(%error, "the plugins cannot be read");
            Vec::new()
        });
        plugins.retain(|plugin| !settings.off.contains(&plugin.manifest.id));
        plugins
    }

    pub fn settings(&self) -> Settings {
        self.held().clone()
    }

    /// Changes the settings, and keeps them.
    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut settings = self.held();
        change(&mut settings);
        let mut file = NamedTempFile::new_in(&self.folder)?;
        serde_json::to_writer_pretty(&mut file, &*settings)?;
        file.flush()?;
        file.persist(self.folder.join(SETTINGS))?;
        Ok(())
    }

    fn held(&self) -> MutexGuard<'_, Settings> {
        // A change that panicked left either the old value or the new one.
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read(path: &Path) -> Settings {
    match fs::read(path) {
        Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|error| {
            warn!(%error, "the settings are damaged");
            Settings::default()
        }),
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                warn!(%error, "the settings cannot be read");
            }
            Settings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn the_settings_are_kept_and_one_window_has_them() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let home = Home::open(folder.path())?.ok_or("held")?;
        assert_eq!(home.settings(), Settings::default());
        home.change(|settings| settings.developer = true)?;
        fs::write(home.work().join("left"), b"half a game")?;
        assert!(Home::open(folder.path())?.is_none());
        drop(home);

        let home = Home::open(folder.path())?.ok_or("held")?;
        assert!(home.settings().developer);
        assert_eq!(fs::read_dir(home.work())?.count(), 0);
        Ok(())
    }

    /// The archive of a plugin of the id `quests`.
    fn archive(folder: &Path) -> Result<PathBuf, Box<dyn Error>> {
        let path = folder.join("quests.bathynomos-plugin");
        let mut archive = zip::ZipWriter::new(File::create(&path)?);
        archive.start_file(
            "plugin.toml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )?;
        archive.write_all(
            b"format = 1\nid = \"quests\"\nname = \"Quests\"\nversion = \"1\"\ngives = \"game\"\n\
              [takes]\nfiles = [\"quest\"]\n\
              [exec]\nlinux-x86_64 = [\"{plugin_dir}/plugin.toml\"]\n",
        )?;
        archive.finish()?;
        Ok(path)
    }

    #[test]
    fn an_update_replaces_only_the_plugin_that_it_is_for() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let archive = archive(folder.path())?;
        let home = Home::open(&folder.path().join("home"))?.ok_or("held")?;
        let origin = |sha256: &str| Origin {
            repository: "example.org".into(),
            sha256: sha256.into(),
        };
        let add = |new: &str, replaces: Option<&str>| {
            let published = Published {
                id: "quests",
                origin: origin(new),
                replaces: replaces.map(origin),
            };
            home.add_plugin(&archive, Some(published), &Interrupt::new())?;
            Ok::<_, StoreError>(home.settings().origins.remove("quests"))
        };
        // The player has it no more.
        assert_eq!(add("2", Some("1"))?, None);
        assert!(home.plugins().list()?.is_empty());

        assert_eq!(add("1", None)?, Some(origin("1")));
        assert_eq!(add("2", Some("1"))?, Some(origin("2")));
        assert_eq!(add("3", Some("1"))?, Some(origin("2")));

        // The player put their own in its place.
        home.add_plugin(&archive, None, &Interrupt::new())?;
        assert_eq!(add("3", Some("2"))?, None);
        Ok(())
    }

    #[test]
    fn damaged_settings_are_those_of_a_first_start() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        fs::write(folder.path().join(SETTINGS), b"{")?;
        let home = Home::open(folder.path())?.ok_or("held")?;
        assert_eq!(home.settings(), Settings::default());
        Ok(())
    }
}
