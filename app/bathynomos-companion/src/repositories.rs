//! The repositories that the player added: their plugins are installed and updated from here.

use std::io::{self, Seek as _};
use std::pin::Pin;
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
use crate::home::{Home, Origin, Repository, home};
use crate::options::keep;
use crate::passwords;
use crate::preparation::{list, map, text};
use crate::told::told_to_window;

pub struct RepositoriesRust {
    pub(crate) list: QList<QVariant>,
    pub(crate) adding: bool,
    pub(crate) failure: Failure,
    rows: Vec<Row>,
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

told_to_window! { Repositories:
    set_adding(adding: bool), adding_changed;
    set_failure(failure: Failure), failure_changed;
}

impl Repositories {
    pub fn add(mut self: Pin<&mut Self>, address: &QString, key: &QString) {
        let Some(home) = home().filter(|_| !self.adding) else {
            return;
        };
        let Ok(address) = Address::parse(&address.to_string()) else {
            return self.set_failure(Failure::WrongAddress);
        };
        let key = Some(key.to_string()).filter(|key| !key.trim().is_empty());
        let there = self.row(&address.to_string());
        let there = there.map(|place| self.rows[place].repository.clone());
        if key.is_none() && there.is_some() {
            return self.set_failure(Failure::AlreadyThere);
        }
        let asked = self.as_mut().ask(move |window| {
            let added = read_new(home, address, key.as_deref(), there);
            // The window may be gone.
            let _ = window.queue(move |repositories| repositories.hear_of_new(added));
        });
        if asked {
            self.as_mut().set_failure(Failure::None);
            self.set_adding(true);
        }
    }

    fn hear_of_new(mut self: Pin<&mut Self>, added: Result<(Repository, Index), Trouble>) {
        self.as_mut().set_adding(false);
        let (repository, index) = match added {
            Ok(added) => added,
            Err(trouble) => {
                warn!(%trouble, "a repository is not added");
                return self.set_failure(trouble.failure());
            }
        };
        let place = self.row(&repository.address);
        let row = Row {
            index: Some(index),
            checked: Some(QTime::current_time()),
            ..Row::new(repository)
        };
        let mut rust = self.as_mut().rust_mut();
        match place {
            Some(place) => rust.rows[place] = row,
            None => rust.rows.push(row),
        }
        self.as_mut().refresh();
        self.added();
    }

    pub fn start_over(self: Pin<&mut Self>) {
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
        keep(|settings| {
            settings.repositories.retain(|it| it.address != address);
            settings.origins.retain(|_, it| it.repository != address);
        });
        let row = self.as_mut().rust_mut().rows.remove(place);
        if row.repository.private {
            self.as_mut().ask(move |_| {
                if let Err(error) = passwords::forget(&address) {
                    warn!(%error, "the system still has the key of a repository");
                }
            });
        }
        self.as_mut().refresh();
        self.plugins_changed();
    }

    pub fn update_by_itself(mut self: Pin<&mut Self>, address: &QString, automatic: bool) {
        let address = address.to_string();
        let Some(place) = self.row(&address) else {
            return;
        };
        self.as_mut().rust_mut().rows[place].repository.automatic = automatic;
        keep(|settings| {
            let mut repositories = settings.repositories.iter_mut();
            if let Some(repository) = repositories.find(|it| it.address == address) {
                repository.automatic = automatic;
            }
        });
        self.refresh();
    }

    pub fn update_all(mut self: Pin<&mut Self>) {
        if !home().is_some_and(|home| home.settings().developer) {
            return;
        }
        for place in 0..self.rows.len() {
            if self.rows[place].repository.automatic {
                self.as_mut().work(place, update);
            }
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
        let index = self.rows[place].index.as_ref();
        let listed = index.and_then(|index| index.plugins.iter().find(|it| it.id == id));
        let Some(listed) = listed.cloned() else {
            return;
        };
        self.work(place, move |home, repository| {
            let installed = open(repository)
                .and_then(|client| install(home, &client, &repository.address, &listed));
            Done {
                index: None,
                installed: installed.is_ok(),
                trouble: installed.err(),
            }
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
            self.as_mut().rust_mut().rows[place].busy = true;
            self.refresh();
        }
    }

    fn hear(mut self: Pin<&mut Self>, address: &str, done: Done) {
        if done.installed {
            self.as_mut().plugins_changed();
        }
        // The repositories may be others by now.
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
            row.repository.name.clone_from(&index.name);
            row.index = Some(index);
            row.checked = Some(QTime::current_time());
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
        let is_it = |row: &Row| row.repository.address.eq_ignore_ascii_case(address);
        self.rows.iter().position(is_it)
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        let list = shown(&self.rows);
        self.as_mut().rust_mut().list = list;
        self.list_changed();
    }
}

/// Reads a repository for the first time, then keeps it and its key. One that is `there`
/// already stays as it is, with this key.
fn read_new(
    home: &Home,
    address: Address,
    key: Option<&str>,
    there: Option<Repository>,
) -> Result<(Repository, Index), Trouble> {
    let mut repository = there.unwrap_or_else(|| Repository {
        address: address.to_string(),
        name: String::new(),
        private: false,
        automatic: true,
    });
    let key = key.map(str::trim);
    let index = Client::new(agent(USER_AGENT, DEADLINE), address, key)?.index()?;
    if let Some(key) = key {
        passwords::keep(&repository.address, key)?;
    }
    repository.name.clone_from(&index.name);
    repository.private = key.is_some();
    let kept = repository.clone();
    home.change(|settings| {
        let repositories = &mut settings.repositories;
        match repositories
            .iter_mut()
            .find(|it| it.address == kept.address)
        {
            Some(there) => *there = kept,
            None => repositories.push(kept),
        }
    })?;
    Ok((repository, index))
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

/// Reads the list of a repository, and installs what changed in it if it updates by itself.
fn update(home: &Home, repository: &Repository) -> Done {
    let read = open(repository).and_then(|client| {
        let index = client.index()?;
        Ok((client, index))
    });
    let (client, index) = match read {
        Ok(read) => read,
        Err(trouble) => {
            return Done {
                trouble: Some(trouble),
                ..Done::default()
            };
        }
    };
    let mut done = Done::default();
    if repository.automatic {
        for listed in &index.plugins {
            let origin = home.settings().origins.remove(&listed.id);
            if !is_update(listed, &repository.address, origin.as_ref()) {
                continue;
            }
            match install(home, &client, &repository.address, listed) {
                Ok(()) => done.installed = true,
                Err(trouble) => done.trouble = Some(trouble),
            }
        }
    }
    done.index = Some(index);
    done
}

/// Whether the plugin that comes from `origin` is not the one that the repository there has now.
fn is_update(listed: &Listed, address: &str, origin: Option<&Origin>) -> bool {
    let is_other = |origin: &Origin| origin.repository == address && origin.sha256 != listed.sha256;
    listed.runs && origin.is_some_and(is_other)
}

fn install(home: &Home, client: &Client, address: &str, listed: &Listed) -> Result<(), Trouble> {
    let mut archive = NamedTempFile::new_in(home.work())?;
    client.fetch(listed, &mut archive)?;
    archive.rewind()?;
    let origin = Origin {
        repository: address.to_owned(),
        sha256: listed.sha256.clone(),
    };
    let origin = Some((listed.id.as_str(), origin));
    Ok(home.add_plugin(archive.path(), origin, &Interrupt::new())?)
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
