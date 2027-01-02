//! The settings of the app, and the plugins that the player added.

use std::pin::Pin;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use bathynomos_prepare::Interrupt;
use bathynomos_prepare::plugin::{Plugin, PluginOption, StoreError, Value};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QUrl,
    QVariant,
};
use tracing::{error, warn};

use crate::bridge::ffi::{Access, Options, Refusal};
use crate::home::{Closed, Home, Settings, closed, home};
use crate::language;
use crate::preparation::{list, map, path_of, text};

/// The role of the model, `Qt::UserRole`.
const PLUGIN: i32 = 0x100;

/// How much is told of what is wrong in a manifest, which can hold anything.
const LONGEST_DETAIL: usize = 300;

pub struct OptionsRust {
    pub(crate) access: Access,
    pub(crate) developer: bool,
    /// Whether covers can come from SteamGridDB, with this key.
    pub(crate) covers: bool,
    pub(crate) cover_key: QString,
    /// Where a player finds theirs.
    pub(crate) key_page: QString,
    pub(crate) adding: bool,
    /// Why the last plugin was not added.
    pub(crate) refusal: Refusal,
    pub(crate) detail: QString,
    plugins: Vec<Added>,
    /// The thread that adds a plugin, and what stops it.
    addition: Option<(JoinHandle<()>, Arc<Interrupt>)>,
}

/// A plugin that the player added.
#[derive(Clone, PartialEq)]
struct Added {
    plugin: Plugin,
    used: bool,
    /// The address of the repository that it comes from.
    repository: Option<String>,
}

impl Default for OptionsRust {
    fn default() -> Self {
        let settings = home().map(Home::settings).unwrap_or_default();
        Self {
            access: match closed() {
                None => Access::Open,
                Some(Closed::Elsewhere) => Access::Elsewhere,
                Some(Closed::Failed) => Access::Failed,
            },
            developer: settings.developer,
            covers: settings.covers,
            cover_key: QString::from(&settings.cover_key),
            key_page: QString::from(bathynomos_steamgriddb::KEY_PAGE),
            adding: false,
            refusal: Refusal::None,
            detail: QString::default(),
            plugins: home().map(added).unwrap_or_default(),
            addition: None,
        }
    }
}

impl Drop for OptionsRust {
    fn drop(&mut self) {
        if let Some((adding, interrupt)) = self.addition.take() {
            interrupt.stop();
            if adding.join().is_err() {
                error!("a thread panicked");
            }
        }
    }
}

impl Options {
    pub fn choose_developer(mut self: Pin<&mut Self>, developer: bool) {
        if self.developer != developer {
            keep(|settings| settings.developer = developer);
            self.as_mut().rust_mut().developer = developer;
            self.developer_changed();
        }
    }

    pub fn choose_covers(mut self: Pin<&mut Self>, covers: bool) {
        if self.covers != covers {
            keep(|settings| settings.covers = covers);
            self.as_mut().rust_mut().covers = covers;
            self.covers_changed();
        }
    }

    pub fn choose_cover_key(mut self: Pin<&mut Self>, key: QString) {
        let key = key.to_string().trim().to_owned();
        let shown = QString::from(&key);
        if self.cover_key != shown {
            keep(|settings| settings.cover_key = key);
            self.as_mut().rust_mut().cover_key = shown;
            self.cover_key_changed();
        }
    }

    pub fn add_plugin(mut self: Pin<&mut Self>, archive: &QUrl) {
        let (Some(home), Some(archive)) = (home(), path_of(archive)) else {
            return;
        };
        if self.adding {
            return;
        }
        let window = self.qt_thread();
        let interrupt = Arc::new(Interrupt::new());
        let stopped = Arc::clone(&interrupt);
        // A plugin can be large.
        let adding = thread::Builder::new().name("plugin".into()).spawn(move || {
            let added = home.add_plugin(&archive, None, &stopped);
            // The window may be gone.
            let _ = window.queue(move |options| options.added(added));
        });
        match adding {
            Ok(adding) => {
                self.as_mut().rust_mut().addition = Some((adding, interrupt));
                self.as_mut().refuse(Refusal::None, "");
                self.set_adding(true);
            }
            Err(error) => error!(%error, "no thread can start"),
        }
    }

    fn added(mut self: Pin<&mut Self>, added: Result<(), StoreError>) {
        self.as_mut().set_adding(false);
        if let Err(error) = added {
            warn!(%error, "a plugin is not added");
            let refusal = match &error {
                StoreError::NotAPlugin | StoreError::Another => Refusal::NotAPlugin,
                StoreError::Damaged | StoreError::Stopped => Refusal::Damaged,
                StoreError::TooLarge => Refusal::TooLarge,
                StoreError::Manifest(_) | StoreError::Tree(_) => Refusal::Invalid,
                StoreError::Io(_) => Refusal::NotKept,
            };
            let detail = match refusal {
                Refusal::Invalid => error.to_string().chars().take(LONGEST_DETAIL).collect(),
                _ => String::new(),
            };
            self.as_mut().refuse(refusal, &detail);
        }
        self.as_mut().refresh_plugins();
        self.plugins_changed();
    }

    pub fn remove_plugin(mut self: Pin<&mut Self>, plugin: &QString) {
        self.as_mut().change(plugin, |home, plugin| {
            home.plugins().remove(plugin)?;
            // One of this name that comes later is a new one.
            home.change(|settings| {
                settings.off.remove(&plugin.manifest.id);
                settings.origins.remove(&plugin.manifest.id);
            })
        });
        self.plugins_changed();
    }

    pub fn use_plugin(mut self: Pin<&mut Self>, plugin: &QString, used: bool) {
        let id = plugin.to_string();
        keep(|settings| {
            if used {
                settings.off.remove(&id);
            } else {
                settings.off.insert(id);
            }
        });
        self.as_mut().refresh_plugins();
    }

    pub fn choose_option(
        self: Pin<&mut Self>,
        plugin: &QString,
        option: &QString,
        value: &QVariant,
    ) {
        let id = option.to_string();
        self.change(plugin, |home, plugin| {
            let option = plugin.manifest.options.iter().find(|it| it.id == id);
            let Some(option) = option.cloned() else {
                return Ok(());
            };
            let value = match &option.default {
                Value::Switch(_) => value.value().map(Value::Switch),
                Value::Number(_) => value.value().map(Value::Number),
                Value::Text(_) => value
                    .value::<QString>()
                    .map(|text| Value::Text(text.to_string())),
            };
            if let Some(value) = value.filter(|value| option.takes(value)) {
                plugin.choose(&option, value);
            }
            home.plugins().keep(plugin)
        });
    }

    pub fn give_file(self: Pin<&mut Self>, plugin: &QString, asked: &QString, file: &QUrl) {
        let id = asked.to_string();
        self.change(plugin, |home, plugin| {
            let asked = plugin.manifest.files.iter().find(|it| it.id == id);
            if let Some(asked) = asked.cloned() {
                plugin.give(&asked, path_of(file));
            }
            home.plugins().keep(plugin)
        });
    }

    fn change(
        self: Pin<&mut Self>,
        id: &QString,
        change: impl FnOnce(&Home, &mut Plugin) -> std::io::Result<()>,
    ) {
        let Some(home) = home() else {
            return;
        };
        let id = id.to_string();
        let plugins = home.plugins().list().unwrap_or_default();
        if let Some(mut plugin) = plugins.into_iter().find(|it| it.manifest.id == id)
            && let Err(error) = change(home, &mut plugin)
        {
            error!(id, %error, "a change of a plugin is not kept");
        }
        self.refresh_plugins();
    }

    pub fn refresh_plugins(mut self: Pin<&mut Self>) {
        let plugins = home().map(added).unwrap_or_default();
        // A row stays as long as its manifest: the window may be in the middle of a change there.
        let is_same = |one: &Added, other: &Added| one.plugin.manifest == other.plugin.manifest;
        for row in (0..self.plugins.len()).rev() {
            if !plugins.iter().any(|new| is_same(new, &self.plugins[row])) {
                self.as_mut().take_out(row);
            }
        }
        for (row, new) in plugins.into_iter().enumerate() {
            if self.plugins.get(row).is_some_and(|old| is_same(old, &new)) {
                self.as_mut().rust_mut().plugins[row] = new;
                continue;
            }
            let place = row as i32;
            self.as_mut()
                .begin_insert_rows(&QModelIndex::default(), place, place);
            self.as_mut().rust_mut().plugins.insert(row, new);
            self.as_mut().end_insert_rows();
        }
        if self.plugins.is_empty() {
            return;
        }
        // Even what is as before: the files given may be gone.
        let first = self.index(0, 0, &QModelIndex::default());
        let last = self.index(self.plugins.len() as i32 - 1, 0, &QModelIndex::default());
        self.data_changed(&first, &last, &QList::default());
    }

    fn take_out(mut self: Pin<&mut Self>, row: usize) {
        let place = row as i32;
        self.as_mut()
            .begin_remove_rows(&QModelIndex::default(), place, place);
        self.as_mut().rust_mut().plugins.remove(row);
        self.end_remove_rows();
    }

    pub fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() {
            0
        } else {
            self.plugins.len() as i32
        }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let added = row.and_then(|row| self.plugins.get(row));
        match added {
            Some(added) if role == PLUGIN => shown(added),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        names.insert(PLUGIN, QByteArray::from("plugin"));
        names
    }

    fn set_adding(mut self: Pin<&mut Self>, adding: bool) {
        self.as_mut().rust_mut().adding = adding;
        self.adding_changed();
    }

    fn refuse(mut self: Pin<&mut Self>, refusal: Refusal, detail: &str) {
        self.as_mut().rust_mut().refusal = refusal;
        self.as_mut().rust_mut().detail = QString::from(detail);
        self.as_mut().refusal_changed();
        self.detail_changed();
    }
}

/// Changes the settings. The app goes on with the change when it cannot be kept.
pub fn keep(change: impl FnOnce(&mut Settings)) {
    if let Some(Err(error)) = home().map(|home| home.change(change)) {
        error!(%error, "the settings are not kept");
    }
}

fn added(home: &Home) -> Vec<Added> {
    let Settings {
        off,
        origins,
        repositories,
        ..
    } = home.settings();
    let is_there = |address: &str| repositories.iter().any(|it| it.address == address);
    let plugins = home.plugins().list().unwrap_or_else(|error| {
        error!(%error, "the plugins cannot be read");
        Vec::new()
    });
    let added = plugins.into_iter().map(|plugin| Added {
        used: !off.contains(&plugin.manifest.id),
        repository: origins
            .get(&plugin.manifest.id)
            .map(|origin| origin.repository.clone())
            .filter(|address| is_there(address)),
        plugin,
    });
    added.collect()
}

/// A plugin as the window shows it.
fn shown(added: &Added) -> QVariant {
    let Added { plugin, used, .. } = added;
    let language = language::spoken();
    let manifest = &plugin.manifest;
    let options = manifest.options.iter();
    let options = options.map(|option| shown_option(plugin, option, &language));
    let files = manifest.files.iter().map(|asked| {
        let path = plugin.file(asked).and_then(|path| path.file_name());
        map(&[
            ("id", text(&asked.id)),
            ("label", text(manifest.translated(&asked.label, &language))),
            ("required", QVariant::from(&asked.required)),
            ("file", text(&path.unwrap_or_default().to_string_lossy())),
        ])
    });
    map(&[
        ("id", text(&manifest.id)),
        ("name", text(manifest.translated(&manifest.name, &language))),
        ("version", text(&manifest.version)),
        ("runs", QVariant::from(&manifest.exec.is_some())),
        ("used", QVariant::from(used)),
        (
            "repository",
            text(added.repository.as_deref().unwrap_or_default()),
        ),
        ("options", list(options)),
        ("files", list(files)),
    ])
}

fn shown_option(plugin: &Plugin, option: &PluginOption, language: &str) -> QVariant {
    let translated = |it: &str| QString::from(plugin.manifest.translated(it, language));
    let value = match plugin.value(option) {
        Value::Switch(on) => QVariant::from(on),
        Value::Number(number) => QVariant::from(number),
        Value::Text(value) => text(value),
    };
    let choices = option.choices.iter().map(|choice| text(choice));
    let labels = option.choices.iter().map(|choice| translated(choice));
    map(&[
        ("id", text(&option.id)),
        ("label", QVariant::from(&translated(&option.label))),
        ("value", value),
        ("choices", list(choices)),
        (
            "labels",
            QVariant::from(&QStringList::from(&labels.collect::<QList<_>>())),
        ),
    ])
}
