//! The repositories that the player added: their plugins are installed and updated from here.

use std::io::{self, Seek as _};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use bathynomos_plugin_repository::{Address, Client, Error, Index, IndexError, Listed};
use bathynomos_prepare::Interrupt;
use bathynomos_prepare::plugin::StoreError;
use bathynomos_steamgriddb::agent;
use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QList, QString, QTime, QVariant};
use tempfile::NamedTempFile;
use tracing::{error, warn};

use crate::bridge::ffi::{Failure, Repositories};
use crate::covers::{DEADLINE, USER_AGENT};
use crate::home::{Home, Origin, Published, Repository, home};
use crate::options::keep;
use crate::passwords;
use crate::preparation::{list, map, text};
use crate::told::told_to_window;

pub struct RepositoriesRust {
    pub(crate) list: QList<QVariant>,
    pub(crate) adding: bool,
    pub(crate) failure: Failure,
    rows: Vec<Row>,
    /// The number of the last addition: the player gave up those before it.
    additions: Arc<AtomicU64>,
}

/// A repository, and what is known of it since the app opened.
struct Row {
    repository: Repository,
    index: Option<Index>,
    /// When its list was read.
    checked: Option<QTime>,
    /// Something is asked of it.
    busy: bool,
    failure: Failure,
}

impl Row {
    fn new(repository: Repository) -> Self {
        Self {
            repository,
            index: None,
            checked: None,
            busy: false,
            failure: Failure::None,
        }
    }

    fn is_at(&self, address: &Address) -> bool {
        Address::parse(&self.repository.address).is_ok_and(|it| it.is_same(address))
    }

    /// Takes the list that was just read.
    fn show(&mut self, index: Index) {
        self.repository.name.clone_from(&index.name);
        self.index = Some(index);
        self.checked = Some(QTime::current_time());
    }
}

impl Default for RepositoriesRust {
    fn default() -> Self {
        let repositories = home().map(|home| home.settings().repositories);
        let rows = repositories.unwrap_or_default().into_iter().map(Row::new);
        let rows = rows.collect::<Vec<_>>();
        Self {
            list: shown(&rows),
            adding: false,
            failure: Failure::None,
            rows,
            additions: Arc::default(),
        }
    }
}

/// What went wrong with a repository.
#[derive(Debug, thiserror::Error)]
enum Trouble {
    #[error(transparent)]
    Repository(#[from] Error),
    #[error("a plugin is not installed: {0}")]
    Store(#[from] StoreError),
    #[error("the key is not kept: {0}")]
    Passwords(#[from] keyring::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Trouble {
    fn failure(&self) -> Failure {
        match self {
            Self::Repository(error) => match error {
                Error::Closed => Failure::Closed,
                Error::Key => Failure::Key,
                Error::Missing => Failure::Empty,
                Error::Busy => Failure::Busy,
                Error::Unreachable(_) => Failure::Unreachable,
                Error::Index(IndexError::NeedsNewer) => Failure::NeedsNewer,
                Error::Index(_) => Failure::Invalid,
                Error::Damaged => Failure::Damaged,
                Error::Write(_) => Failure::NotInstalled,
            },
            Self::Passwords(_) => Failure::NoPasswords,
            Self::Store(_) | Self::Io(_) => Failure::NotInstalled,
        }
    }
}

/// What a thread did with a repository that is there.
#[derive(Default)]
struct Done {
    index: Option<Index>,
    installed: bool,
    trouble: Option<Trouble>,
}

impl From<Trouble> for Done {
    fn from(trouble: Trouble) -> Self {
        Self {
            trouble: Some(trouble),
            ..Self::default()
        }
    }
}

told_to_window! { Repositories:
    set_adding(adding: bool), adding_changed;
    set_failure(failure: Failure), failure_changed;
}

impl Repositories {
    pub fn add(mut self: Pin<&mut Self>, address: &QString, key: &QString) {
        if self.adding {
            return;
        }
        let Ok(address) = Address::parse(&address.to_string()) else {
            return self.set_failure(Failure::WrongAddress);
        };
        let key = Some(key.to_string().trim().to_owned()).filter(|key| !key.is_empty());
        let place = self.rows.iter().position(|row| row.is_at(&address));
        if let Some(place) = place
            && (key.is_none() || self.rows[place].busy)
        {
            return self.set_failure(Failure::AlreadyThere);
        }
        // One that is there keeps its address as it was written, by which its key is known.
        let shown = match place {
            Some(place) => self.rows[place].repository.address.clone(),
            None => address.to_string(),
        };
        let number = self.additions.fetch_add(1, Ordering::Relaxed) + 1;
        let last = Arc::clone(&self.additions);
        let known = shown.clone();
        let asked = self.as_mut().ask(move |window| {
            let is_late = || last.load(Ordering::Relaxed) != number;
            let read = read_new(&known, address, key.as_deref(), is_late);
            let is_private = key.is_some();
            // The window may be gone.
            let _ = window.queue(move |repositories| {
                repositories.hear_of_new(number, known, is_private, read);
            });
        });
        if asked {
            self.as_mut().set_failure(Failure::None);
            self.as_mut().set_adding(true);
            self.set_busy(&shown, true);
        }
    }

    fn hear_of_new(
        mut self: Pin<&mut Self>,
        number: u64,
        address: String,
        private: bool,
        read: Result<Option<Index>, Trouble>,
    ) {
        self.as_mut().set_busy(&address, false);
        let is_last = self.additions.load(Ordering::Relaxed) == number;
        if is_last {
            self.as_mut().set_adding(false);
        }
        let index = match read {
            Ok(Some(index)) => index,
            Ok(None) => return,
            Err(trouble) => {
                warn!(address, %trouble, "a repository is not added");
                if is_last {
                    self.set_failure(trouble.failure());
                }
                return;
            }
        };
        let place = match self.row(&address) {
            Some(place) => place,
            None => {
                let row = Row::new(Repository {
                    address,
                    name: String::new(),
                    private,
                    automatic: true,
                });
                self.as_mut().rust_mut().rows.push(row);
                self.rows.len() - 1
            }
        };
        let row = &mut self.as_mut().rust_mut().rows[place];
        row.repository.private = private;
        row.failure = Failure::None;
        row.show(index);
        self.as_mut().keep_row(place);
        self.as_mut().refresh();
        if is_last {
            self.added();
        }
    }

    /// Keeps a repository among the settings as it is now.
    fn keep_row(self: Pin<&mut Self>, place: usize) {
        let repository = self.rows[place].repository.clone();
        keep(|settings| {
            let mut there = settings.repositories.iter_mut();
            match there.find(|it| it.address == repository.address) {
                Some(there) => *there = repository,
                None => settings.repositories.push(repository),
            }
        });
    }

    pub fn start_over(mut self: Pin<&mut Self>) {
        self.additions.fetch_add(1, Ordering::Relaxed);
        self.as_mut().set_adding(false);
        self.set_failure(Failure::None);
    }

    pub fn key_page(&self, address: &QString) -> QString {
        let address = Address::parse(&address.to_string()).ok();
        let page = address.and_then(|address| address.key_page());
        QString::from(&page.unwrap_or_default())
    }

    pub fn forget(mut self: Pin<&mut Self>, address: &QString) {
        let address = address.to_string();
        let Some(place) = self.row(&address) else {
            return;
        };
        // What is being installed would be of no repository.
        if self.rows[place].busy {
            return;
        }
        if !self.rows[place].repository.private {
            return self.take_out(&address);
        }
        let known = address.clone();
        let asked = self.as_mut().ask(move |window| {
            if let Err(error) = passwords::forget(&known) {
                warn!(%error, "the system still has the key of a repository");
            }
            let _ = window.queue(move |repositories| repositories.take_out(&known));
        });
        if asked {
            self.set_busy(&address, true);
        }
    }

    fn take_out(mut self: Pin<&mut Self>, address: &str) {
        self.as_mut()
            .rust_mut()
            .rows
            .retain(|row| row.repository.address != address);
        keep(|settings| {
            settings.repositories.retain(|it| it.address != address);
            settings.origins.retain(|_, it| it.repository != address);
        });
        self.as_mut().refresh();
        self.plugins_changed();
    }

    pub fn update_by_itself(mut self: Pin<&mut Self>, address: &QString, automatic: bool) {
        let Some(place) = self.row(&address.to_string()) else {
            return;
        };
        self.as_mut().rust_mut().rows[place].repository.automatic = automatic;
        self.as_mut().keep_row(place);
        self.refresh();
    }

    pub fn update_all(mut self: Pin<&mut Self>) {
        if !home().is_some_and(|home| home.settings().developer) {
            return;
        }
        for place in 0..self.rows.len() {
            self.as_mut().work(place, update);
        }
    }

    pub fn check(self: Pin<&mut Self>, address: &QString) {
        if let Some(place) = self.row(&address.to_string()) {
            self.work(place, update);
        }
    }

    pub fn install(self: Pin<&mut Self>, address: &QString, plugin: &QString) {
        let id = plugin.to_string();
        let Some(place) = self.row(&address.to_string()) else {
            return;
        };
        self.work(place, move |home, repository| {
            install_one(home, repository, &id)
        });
    }

    /// Does something with a repository in a thread, unless it is busy.
    fn work(
        mut self: Pin<&mut Self>,
        place: usize,
        work: impl FnOnce(&Home, &Repository) -> Done + Send + 'static,
    ) {
        let (Some(home), false) = (home(), self.rows[place].busy) else {
            return;
        };
        let repository = self.rows[place].repository.clone();
        let asked = self.as_mut().ask(move |window| {
            let done = work(home, &repository);
            // The window may be gone.
            let _ = window.queue(move |repositories| {
                repositories.hear(&repository.address, done);
            });
        });
        if asked {
            let address = self.rows[place].repository.address.clone();
            self.set_busy(&address, true);
        }
    }

    fn set_busy(mut self: Pin<&mut Self>, address: &str, busy: bool) {
        if let Some(place) = self.row(address) {
            self.as_mut().rust_mut().rows[place].busy = busy;
            self.refresh();
        }
    }

    fn hear(mut self: Pin<&mut Self>, address: &str, done: Done) {
        if done.installed {
            self.as_mut().plugins_changed();
        }
        let Some(place) = self.row(address) else {
            return;
        };
        let mut rust = self.as_mut().rust_mut();
        let row = &mut rust.rows[place];
        row.busy = false;
        row.failure = match done.trouble {
            Some(trouble) => {
                warn!(address, %trouble, "a repository does not give its plugins");
                trouble.failure()
            }
            None => Failure::None,
        };
        if let Some(index) = done.index {
            let is_renamed = row.repository.name != index.name;
            row.show(index);
            if is_renamed {
                self.as_mut().keep_row(place);
            }
        }
        self.refresh();
    }

    /// Whether the thread could start. Nothing waits for its end: a repository can take long to
    /// answer, and a plugin that is half added is deleted at the next start.
    fn ask(self: Pin<&mut Self>, work: impl FnOnce(CxxQtThread<Self>) + Send + 'static) -> bool {
        let window = self.qt_thread();
        let asked = thread::Builder::new()
            .name("repository".into())
            .spawn(move || work(window));
        if let Err(error) = &asked {
            error!(%error, "no thread can start");
        }
        asked.is_ok()
    }

    fn row(&self, address: &str) -> Option<usize> {
        let is_it = |row: &Row| row.repository.address == address;
        self.rows.iter().position(is_it)
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        let list = shown(&self.rows);
        self.as_mut().rust_mut().list = list;
        self.list_changed();
    }
}

/// Reads a repository for the first time, and keeps its key under `shown`. Gives nothing once
/// the player gave up.
fn read_new(
    shown: &str,
    address: Address,
    key: Option<&str>,
    is_late: impl Fn() -> bool,
) -> Result<Option<Index>, Trouble> {
    let index = Client::new(agent(USER_AGENT, DEADLINE), address, key)?.index()?;
    if is_late() {
        return Ok(None);
    }
    if let Some(key) = key {
        passwords::keep(shown, key)?;
    }
    Ok(Some(index))
}

fn open(repository: &Repository) -> Result<Client, Trouble> {
    let address = Address::parse(&repository.address).map_err(|_| Error::Missing)?;
    let key = match repository.private {
        true => Some(passwords::get(&repository.address)?),
        false => None,
    };
    let agent = agent(USER_AGENT, DEADLINE);
    Ok(Client::new(agent, address, key.as_deref())?)
}

fn read(repository: &Repository) -> Result<(Client, Index), Trouble> {
    let client = open(repository)?;
    let index = client.index()?;
    Ok((client, index))
}

/// Reads the list of a repository, and installs what changed in it if it updates by itself.
fn update(home: &Home, repository: &Repository) -> Done {
    let (client, index) = match read(repository) {
        Ok(read) => read,
        Err(trouble) => return trouble.into(),
    };
    let mut done = Done::default();
    if repository.automatic {
        for listed in &index.plugins {
            let origin = home.settings().origins.remove(&listed.id);
            if !is_update(listed, &repository.address, origin.as_ref()) {
                continue;
            }
            match install(home, &client, &repository.address, listed, origin) {
                Ok(()) => done.installed = true,
                Err(trouble) => done.trouble = Some(trouble),
            }
        }
    }
    done.index = Some(index);
    done
}

/// Installs a plugin that the player chose, as the repository has it now.
fn install_one(home: &Home, repository: &Repository, id: &str) -> Done {
    let (client, index) = match read(repository) {
        Ok(read) => read,
        Err(trouble) => return trouble.into(),
    };
    let listed = index.plugins.iter().find(|it| it.id == id);
    let installed = listed
        .ok_or(Trouble::Repository(Error::Missing))
        .and_then(|listed| install(home, &client, &repository.address, listed, None));
    Done {
        installed: installed.is_ok(),
        trouble: installed.err(),
        index: Some(index),
    }
}

/// Whether the plugin that comes from `origin` is not the one that the repository there has now.
fn is_update(listed: &Listed, address: &str, origin: Option<&Origin>) -> bool {
    let is_other = |origin: &Origin| origin.repository == address && origin.sha256 != listed.sha256;
    listed.runs && origin.is_some_and(is_other)
}

/// An update `replaces` the plugin of this origin.
fn install(
    home: &Home,
    client: &Client,
    address: &str,
    listed: &Listed,
    replaces: Option<Origin>,
) -> Result<(), Trouble> {
    let mut archive = NamedTempFile::new_in(home.work())?;
    client.fetch(listed, &mut archive)?;
    archive.rewind()?;
    let origin = Origin {
        repository: address.to_owned(),
        sha256: listed.sha256.clone(),
    };
    let published = Published {
        id: &listed.id,
        origin,
        replaces,
    };
    Ok(home.add_plugin(archive.path(), Some(published), &Interrupt::new())?)
}

/// The repositories as the window shows them.
fn shown(rows: &[Row]) -> QList<QVariant> {
    let origins = home().map(|home| home.settings().origins);
    let origins = origins.unwrap_or_default();
    let rows = rows.iter().map(|row| {
        let repository = &row.repository;
        let listed = row.index.iter().flat_map(|index| &index.plugins);
        // Those that the player has are with the plugins.
        let offers = listed.filter_map(|listed| {
            let origin = origins.get(&listed.id);
            let has = origin.is_some_and(|it| it.repository == repository.address);
            let update = is_update(listed, &repository.address, origin);
            (!has || update).then(|| {
                map(&[
                    ("id", text(&listed.id)),
                    ("name", text(&listed.name)),
                    ("version", text(&listed.version)),
                    ("runs", QVariant::from(&listed.runs)),
                    ("update", QVariant::from(&update)),
                ])
            })
        });
        let checked = row.checked.as_ref().map(QVariant::from);
        map(&[
            ("address", text(&repository.address)),
            ("name", text(&repository.name)),
            ("private", QVariant::from(&repository.private)),
            ("automatic", QVariant::from(&repository.automatic)),
            (
                "asksForKey",
                QVariant::from(&matches!(
                    row.failure,
                    Failure::Key | Failure::Closed | Failure::NoPasswords
                )),
            ),
            ("busy", QVariant::from(&row.busy)),
            ("failure", QVariant::from(&row.failure.repr)),
            ("checked", checked.unwrap_or_default()),
            ("offers", list(offers)),
        ])
    });
    QList::from(rows.collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_archive_of_the_repository_of_a_plugin_is_an_update() {
        let listed = Listed {
            id: "zip".into(),
            name: "Zip".into(),
            version: "2".into(),
            runs: true,
            file: "zip.bathynomos-plugin".into(),
            size: 1,
            sha256: "new".into(),
        };
        let origin = |repository: &str, sha256: &str| Origin {
            repository: repository.into(),
            sha256: sha256.into(),
        };
        for (repository, sha256, expected) in [
            ("example.org", "old", true),
            ("example.org", "new", false),
            ("example.com", "old", false),
        ] {
            let origin = origin(repository, sha256);
            assert_eq!(is_update(&listed, "example.org", Some(&origin)), expected);
        }
        assert!(!is_update(&listed, "example.org", None));
    }
}
