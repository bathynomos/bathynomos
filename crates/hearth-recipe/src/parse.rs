//! Reading `recipe.toml`, and refusing one that breaks the format; its checks also serve
//! [`crate::index`].

use std::collections::{BTreeMap, HashSet};
use std::num::NonZeroU64;

use hearth_games::{Position, SystemId, is_storable};
use serde::Deserialize;

use crate::command::{Part, Setting, Template};
use crate::text::line_fault;
use crate::{
    Action, Answer, ArchiveFormat, Build, Content, Download, GameSaves, Kind, Layer, LayerPath,
    Licence, Marks, Offered, Place, PlayerFile, Publisher, RECIPE, Recipe, Shared, SignIn, Text,
    Words,
};

/// The format this version reads, of a recipe and of an index.
const FORMAT: i64 = 1;

const ID_LIMIT: usize = 64;

/// Most buttons that an action presses together.
const COMBINATION_LIMIT: usize = 4;

/// Why a recipe, or an index of recipes, is refused. The sentences are for its author.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum RecipeError {
    #[error("format {0} needs a newer Hearth")]
    NewerFormat(i64),
    #[error("{0} cannot be read: {1}")]
    Syntax(&'static str, String),
    #[error("{0}")]
    Invalid(String),
    /// It passes itself off as Hearth's.
    #[error("{0}")]
    NotHearths(String),
}

/// Most downloads of a recipe, and most files that it asks of the player.
const PARTS_LIMIT: usize = 32;

/// Most hosts that the pages of a sign-in come from.
const HOSTS_LIMIT: usize = 16;

pub(crate) type Result<T> = std::result::Result<T, RecipeError>;

pub(crate) fn invalid(message: impl Into<String>) -> RecipeError {
    RecipeError::Invalid(message.into())
}

pub(crate) fn need(holds: bool, message: impl FnOnce() -> String) -> Result<()> {
    if holds {
        Ok(())
    } else {
        Err(invalid(message()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    id: String,
    revision: NonZeroU64,
    #[serde(rename = "type")]
    kind: RawKind,
    title: Text,
    version: String,
    cover: Option<String>,
    #[serde(default)]
    network: bool,
    #[serde(default)]
    drives: bool,
    game_saves: Option<RawGameSaves>,
    keyboard: Option<RawKeyboard>,
    licence: String,
    sources: String,
    build: RawBuild,
    builder: Option<String>,
    exec: Vec<String>,
    download: Vec<RawDownload>,
    #[serde(default)]
    file: Vec<RawFile>,
    prepare: Option<RawPrepare>,
    #[serde(default)]
    environment: BTreeMap<String, String>,
    marks: Option<Marks>,
    #[serde(default)]
    action: Vec<RawAction>,
    #[serde(default)]
    settings: BTreeMap<String, BTreeMap<String, String>>,
    shared: Option<RawShared>,
    #[serde(default)]
    saves: RawSaves,
    #[serde(rename = "sign-in")]
    sign_in: Option<RawSignIn>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawKind {
    Game,
    App,
    Store,
}

impl From<RawKind> for Kind {
    fn from(kind: RawKind) -> Self {
        match kind {
            RawKind::Game => Self::Game,
            RawKind::App => Self::App,
            RawKind::Store => Self::Store,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawKeyboard {
    OnRequest,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawBuild {
    Official,
    Rebuilt,
    Modified,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDownload {
    url: String,
    size: NonZeroU64,
    sha256: String,
    kind: RawDownloadKind,
    unpacked: Option<NonZeroU64>,
    root: Option<String>,
    inner: Option<String>,
    into: Option<String>,
    name: Option<String>,
    executable: Option<bool>,
    from: Option<String>,
    licence: Option<String>,
    sources: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawDownloadKind {
    Tar,
    Zip,
    AppImage,
    File,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    id: String,
    label: Text,
    names: Option<Vec<String>>,
    extensions: Option<Vec<String>>,
    folder_with: Option<String>,
    #[serde(default)]
    optional: bool,
    place: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPrepare {
    exec: Vec<String>,
    space: NonZeroU64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAction {
    name: Text,
    sends: Vec<Position>,
    at: Option<Position>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShared {
    id: String,
    title: Text,
    place: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSignIn {
    page: String,
    hosts: Vec<String>,
    answer: RawAnswer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAnswer {
    page: String,
    parameter: Option<String>,
    member: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGameSaves {
    systems: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSaves {
    local: Vec<String>,
}

impl Recipe {
    /// Reads the text of a `recipe.toml`.
    pub fn parse(text: &str) -> Result<Self> {
        Raw::deserialize(table(RECIPE, text)?)
            .map_err(|error| RecipeError::Syntax(RECIPE, error.to_string()))?
            .check()
    }
}

/// What the text of the file `name` says beside its format, which this version reads.
pub(crate) fn table(name: &'static str, text: &str) -> Result<toml::Table> {
    let mut table: toml::Table =
        toml::from_str(text).map_err(|error| RecipeError::Syntax(name, error.to_string()))?;
    match table.remove("format").and_then(|value| value.as_integer()) {
        Some(FORMAT) => Ok(table),
        Some(format) if format > FORMAT => Err(RecipeError::NewerFormat(format)),
        _ => Err(invalid(format!("the format is not {FORMAT}"))),
    }
}

impl Raw {
    fn check(self) -> Result<Recipe> {
        let kind = self.kind.into();
        let is_app = kind == Kind::App;
        need(is_app || !self.drives, || "drives is for apps".into())?;
        need(is_app || self.game_saves.is_none(), || {
            "game_saves is for apps".into()
        })?;
        need(!self.network || self.game_saves.is_none(), || {
            "game_saves is not for an app with a network".into()
        })?;
        need(self.shared.is_none() || self.game_saves.is_none(), || {
            "game_saves is not for an app with shared data".into()
        })?;
        need(is_app || self.keyboard.is_none(), || {
            "keyboard is for apps".into()
        })?;
        need(
            kind == Kind::Game || (self.marks.is_none() && self.action.is_empty()),
            || "marks and actions are for games".into(),
        )?;
        let is_store = kind == Kind::Store;
        need(
            !is_store
                || (self.file.is_empty()
                    && self.prepare.is_none()
                    && self.settings.is_empty()
                    && self.shared.is_none()
                    && self.saves.local.is_empty()),
            || "file, prepare, settings, shared and saves are not for stores".into(),
        )?;
        need(is_store || self.sign_in.is_none(), || {
            "sign-in is for stores".into()
        })?;
        let downloads = numbered("download", self.download, RawDownload::check)?;
        need(!downloads.is_empty(), || "there is no download".into())?;
        let files = numbered("file", self.file, RawFile::check)?;
        need(downloads.len().max(files.len()) <= PARTS_LIMIT, || {
            format!("there are over {PARTS_LIMIT} downloads or files")
        })?;
        unique(files.iter().map(|file| &file.id), "two files have the id")?;
        apart(
            files
                .iter()
                .flat_map(places)
                .map(|place| format!("{}/{}", place.layer.as_str(), place.path.to_lowercase())),
            "two of the player's files go to",
        )?;
        apart(
            downloads.iter().filter_map(single_file),
            "two downloads bring the file",
        )?;

        let has_app_image = downloads.iter().any(Download::is_app_image);
        let scope = Scope {
            files: &files,
            is_app,
            drives: self.drives,
            game_saves: self.game_saves.is_some(),
        };
        let exec = scope.exec("exec", self.exec, !is_store)?;
        let (prepare, preparation_space) = match self.prepare {
            Some(RawPrepare { exec, space }) => (
                Some(scope.exec("prepare.exec", exec, false)?),
                Some(space.get()),
            ),
            None => (None, None),
        };
        let mut environment = BTreeMap::new();
        for (name, value) in self.environment {
            need(
                is_variable(&name) && !is_reserved(&name, has_app_image),
                || format!("a recipe cannot set {name:?}"),
            )?;
            let value = scope.template(&format!("environment.{name}"), &value, !is_store)?;
            environment.insert(name, value);
        }

        let shared = self.shared.map(RawShared::check).transpose()?;
        let local = self
            .saves
            .local
            .iter()
            .map(|path| {
                layer_path(path)
                    .filter(|path| !path.path.is_empty())
                    .ok_or_else(|| invalid(format!("saves.local has a bad path: {path:?}")))
            })
            .collect::<Result<_>>()?;
        let recipe = Recipe {
            id: id("id", self.id)?,
            revision: self.revision.get(),
            kind,
            title: text("title", self.title)?,
            version: line("version", self.version)?,
            cover: self.cover.map(|name| path("cover", name)).transpose()?,
            network: self.network || is_store,
            drives: self.drives,
            game_saves: self.game_saves.map(RawGameSaves::check).transpose()?,
            keyboard_on_request: self.keyboard.is_some(),
            licence: licence("licence", &self.licence)?,
            sources: https("sources", self.sources)?,
            build: build(self.build, self.builder)?,
            downloads,
            files,
            preparation_space,
            marks: self.marks,
            actions: actions(self.action)?,
            shared,
            local,
            sign_in: self.sign_in.map(RawSignIn::check).transpose()?,
            exec,
            prepare,
            environment,
            words: words(self.settings, is_app)?,
        };
        for file in &recipe.files {
            need(
                !places(file).iter().any(|place| recipe.meets_shared(place)),
                || format!("the file {} is in the way of shared.place", file.id),
            )?;
        }
        Ok(recipe)
    }
}

impl Recipe {
    /// Whether a file at `path` would be in the directory of the shared data, which only the
    /// program fills, or in its way.
    pub fn meets_shared(&self, path: &LayerPath) -> bool {
        let is_within = |inner: &str, outer: &str| {
            inner
                .strip_prefix(outer)
                .is_some_and(|below| below.is_empty() || below.starts_with('/'))
        };
        path.layer == Layer::Home
            && self.shared.as_ref().is_some_and(|shared| {
                is_within(&path.path, &shared.place) || is_within(&shared.place, &path.path)
            })
    }
}

/// Where a file of the player's may go, for one with a place.
fn places(file: &PlayerFile) -> Vec<LayerPath> {
    match (&file.place, &file.offered) {
        (None, _) => Vec::new(),
        (Some(Place::In(directory)), Offered::Names(names)) => names
            .iter()
            .map(|name| LayerPath {
                layer: directory.layer,
                path: below(Some(&directory.path), name),
            })
            .collect(),
        (Some(Place::At(place) | Place::In(place)), _) => vec![place.clone()],
    }
}

/// Where a download of one file goes in the directory of the program.
fn single_file(download: &Download) -> Option<String> {
    match &download.content {
        Content::File { name, .. } => Some(below(download.into.as_deref(), name)),
        Content::Archive { .. } => None,
    }
}

fn below(directory: Option<&str>, name: &str) -> String {
    match directory {
        None | Some("") => name.to_owned(),
        Some(directory) => format!("{directory}/{name}"),
    }
}

/// Checks each table of a list, naming it by its position in the messages.
pub(crate) fn numbered<R, T>(
    name: &str,
    raw: Vec<R>,
    check: impl Fn(R, &str) -> Result<T>,
) -> Result<Vec<T>> {
    raw.into_iter()
        .zip(1..)
        .map(|(raw, number)| check(raw, &format!("{name} {number}")))
        .collect()
}

pub(crate) fn unique<T: Eq + std::hash::Hash + std::fmt::Debug>(
    values: impl IntoIterator<Item = T>,
    message: &str,
) -> Result<()> {
    let mut seen = HashSet::new();
    for value in values {
        need(!seen.contains(&value), || format!("{message} {value:?}"))?;
        seen.insert(value);
    }
    Ok(())
}

/// Refuses two files at one path, and one that would have to be the directory of another.
fn apart(paths: impl IntoIterator<Item = String>, message: &str) -> Result<()> {
    let paths: Vec<_> = paths.into_iter().collect();
    unique(&paths, message)?;
    let known: HashSet<_> = paths.iter().map(String::as_str).collect();
    let taken = paths.iter().find_map(|path| {
        path.match_indices('/')
            .map(|(end, _)| &path[..end])
            .find(|directory| known.contains(directory))
    });
    need(taken.is_none(), || {
        format!("{message} {:?}", taken.unwrap_or_default())
    })
}

pub(crate) fn id(at: &str, id: String) -> Result<String> {
    let valid = (1..=ID_LIMIT).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    need(valid, || {
        format!("{at} is not 1 to {ID_LIMIT} lowercase letters, digits and hyphens: {id:?}")
    })?;
    Ok(id)
}

pub(crate) fn text(at: &str, text: Text) -> Result<Text> {
    match text.fault() {
        None => Ok(text),
        Some(fault) => Err(invalid(format!("{at} {fault}"))),
    }
}

pub(crate) fn line(at: &str, line: String) -> Result<String> {
    match line_fault(&line) {
        None => Ok(line),
        Some(fault) => Err(invalid(format!("{at} {fault}"))),
    }
}

pub(crate) fn path(at: &str, path: String) -> Result<String> {
    need(is_storable(&path), || {
        format!("{at} is not a plain relative path: {path:?}")
    })?;
    Ok(path)
}

fn name(at: &str, name: String) -> Result<String> {
    need(is_storable(&name) && !name.contains('/'), || {
        format!("{at} is not the name of a file: {name:?}")
    })?;
    Ok(name)
}

/// `home/<path>` or `program/<path>`, or either directory alone, ended by its `/`.
fn layer_path(path: &str) -> Option<LayerPath> {
    let (layer, path) = path.split_once('/')?;
    let layer = [Layer::Program, Layer::Home]
        .into_iter()
        .find(|known| known.as_str() == layer)?;
    (path.is_empty() || is_storable(path)).then(|| LayerPath {
        layer,
        path: path.to_owned(),
    })
}

fn https(at: &str, address: String) -> Result<String> {
    let host = address
        .strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or_default();
    let valid = !host.contains('@')
        && host.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')
        && address.bytes().all(|byte| byte.is_ascii_graphic());
    need(valid, || {
        format!("{at} is not an https address: {address:?}")
    })?;
    Ok(address)
}

impl RawSignIn {
    fn check(self) -> Result<SignIn> {
        need((1..=HOSTS_LIMIT).contains(&self.hosts.len()), || {
            format!("sign-in.hosts has none, or over {HOSTS_LIMIT}")
        })?;
        for host in &self.hosts {
            need(is_host(host), || {
                format!("sign-in.hosts has a bad host: {host:?}")
            })?;
        }
        let page = https("sign-in.page", self.page)?;
        let answer_page = https("sign-in.answer.page", self.answer.page)?;
        need(!answer_page.contains(['?', '#']), || {
            "sign-in.answer.page has a query".into()
        })?;
        for address in [&page, &answer_page] {
            let host = address.split('/').nth(2).unwrap_or_default();
            let host = host.split(['?', '#']).next().unwrap_or_default();
            need(is_among(host, &self.hosts), || {
                format!("sign-in.hosts does not have {host:?}")
            })?;
        }
        let answer = match (self.answer.parameter, self.answer.member) {
            (Some(name), None) => Answer::Parameter(line("sign-in.answer.parameter", name)?),
            (None, Some(name)) => Answer::Member(line("sign-in.answer.member", name)?),
            _ => {
                return Err(invalid(
                    "sign-in.answer has one of parameter and member, and not both",
                ));
            }
        };
        Ok(SignIn {
            page,
            hosts: self.hosts,
            answer_page,
            answer,
        })
    }
}

/// Whether `host` is the name of a host on the internet, in lower case.
fn is_host(host: &str) -> bool {
    let is_label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(is_label)
        && !host.ends_with(|last: char| last.is_ascii_digit())
}

/// Whether `host` is one of `hosts`, or under one of them.
fn is_among(host: &str, hosts: &[String]) -> bool {
    hosts.iter().any(|of| {
        host.strip_suffix(of.as_str())
            .is_some_and(|under| under.is_empty() || under.ends_with('.'))
    })
}

impl RawGameSaves {
    fn check(self) -> Result<GameSaves> {
        need(!self.systems.is_empty(), || {
            "game_saves.systems has none".into()
        })?;
        unique(&self.systems, "game_saves.systems has twice")?;
        let systems = self
            .systems
            .iter()
            .map(|name| {
                name.parse()
                    .ok()
                    .filter(|&system| has_save_memory(system))
                    .ok_or_else(|| {
                        invalid(format!(
                            "game_saves.systems has {name:?}, whose saves no app is given"
                        ))
                    })
            })
            .collect::<Result<_>>()?;
        Ok(GameSaves { systems })
    }
}

/// Whether an engine of Hearth's keeps the save of a game as the memory of a cartridge or of a
/// card, rather than as files.
fn has_save_memory(system: SystemId) -> bool {
    match system {
        SystemId::Gba
        | SystemId::Gb
        | SystemId::Gbc
        | SystemId::Nes
        | SystemId::Snes
        | SystemId::Md
        | SystemId::Ps1
        | SystemId::Nds => true,
        SystemId::N3ds | SystemId::Psp | SystemId::Pc | SystemId::Native => false,
    }
}

fn licence(at: &str, expression: &str) -> Result<Licence> {
    Licence::parse(expression)
        .ok_or_else(|| invalid(format!("{at} is not an SPDX expression: {expression:?}")))
}

fn build(build: RawBuild, builder: Option<String>) -> Result<Build> {
    let builder = builder
        .map(|builder| line("builder", builder))
        .transpose()?;
    match (build, builder) {
        (RawBuild::Official, None) => Ok(Build::Official),
        (RawBuild::Rebuilt, Some(builder)) => Ok(Build::Rebuilt { builder }),
        (RawBuild::Modified, Some(builder)) => Ok(Build::Modified { builder }),
        (RawBuild::Official, Some(_)) => Err(invalid("an official build has no builder")),
        (_, None) => Err(invalid("a build that is not official needs its builder")),
    }
}

impl Download {
    pub(crate) fn is_app_image(&self) -> bool {
        matches!(
            self.content,
            Content::Archive {
                format: ArchiveFormat::AppImage,
                ..
            } | Content::Archive { inner: Some(_), .. }
        )
    }
}

impl RawDownload {
    fn check(self, at: &str) -> Result<Download> {
        let refuse = |given: bool, key: &str| {
            need(!given, || {
                format!("{at} has {key}, which its kind does not take")
            })
        };
        let format = match self.kind {
            RawDownloadKind::Tar => Some(ArchiveFormat::Tar),
            RawDownloadKind::Zip => Some(ArchiveFormat::Zip),
            RawDownloadKind::AppImage => Some(ArchiveFormat::AppImage),
            RawDownloadKind::File => None,
        };
        let content = match format {
            None => {
                refuse(self.unpacked.is_some(), "unpacked")?;
                refuse(self.root.is_some(), "root")?;
                refuse(self.inner.is_some(), "inner")?;
                let given = self
                    .name
                    .ok_or_else(|| invalid(format!("{at} is one file and needs a name")))?;
                Content::File {
                    name: name(&format!("{at}, name"), given)?,
                    executable: self.executable.unwrap_or(false),
                }
            }
            Some(format) => {
                refuse(self.name.is_some(), "name")?;
                refuse(self.executable.is_some(), "executable")?;
                if format == ArchiveFormat::AppImage {
                    refuse(self.inner.is_some(), "inner")?;
                }
                let unpacked = self
                    .unpacked
                    .ok_or_else(|| invalid(format!("{at} is an archive and needs unpacked")))?;
                let plain = |key: &str, value: Option<String>| {
                    value
                        .map(|value| path(&format!("{at}, {key}"), value))
                        .transpose()
                };
                Content::Archive {
                    format,
                    unpacked: unpacked.get(),
                    inner: plain("inner", self.inner)?,
                    root: plain("root", self.root)?,
                }
            }
        };
        let publisher = match (self.from, self.licence, self.sources) {
            (None, None, None) => None,
            (Some(from), Some(expression), Some(sources)) => Some(Publisher {
                name: line(&format!("{at}, from"), from)?,
                licence: licence(&format!("{at}, licence"), &expression)?,
                sources: https(&format!("{at}, sources"), sources)?,
            }),
            _ => {
                return Err(invalid(format!(
                    "{at} needs all of from, licence and sources, or none"
                )));
            }
        };
        Ok(Download {
            sha256: digest(&self.sha256)
                .ok_or_else(|| invalid(format!("{at}, sha256 is not 64 hexadecimal digits")))?,
            url: https(&format!("{at}, url"), self.url)?,
            size: self.size.get(),
            content,
            into: self
                .into
                .map(|into| path(&format!("{at}, into"), into))
                .transpose()?,
            publisher,
        })
    }
}

pub(crate) fn digest(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 32];
    for (at, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * at..2 * at + 2)?, 16).ok()?;
    }
    Some(digest)
}

impl RawFile {
    fn check(self, at: &str) -> Result<PlayerFile> {
        let offered = match (self.names, self.extensions, self.folder_with) {
            (Some(names), None, None) => {
                need(!names.is_empty(), || format!("{at}, names is empty"))?;
                let names = names
                    .into_iter()
                    .map(|one| name(&format!("{at}, names"), one))
                    .collect::<Result<_>>()?;
                Offered::Names(names)
            }
            (None, Some(extensions), None) => {
                need(!extensions.is_empty(), || {
                    format!("{at}, extensions is empty")
                })?;
                for extension in &extensions {
                    let valid = !extension.is_empty()
                        && extension
                            .bytes()
                            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
                    need(valid, || {
                        format!(
                            "{at}, extensions has one that is not lowercase letters and digits: \
                             {extension:?}"
                        )
                    })?;
                }
                Offered::Extensions(extensions)
            }
            (None, None, Some(file)) => {
                Offered::FolderWith(name(&format!("{at}, folder_with"), file)?)
            }
            _ => {
                return Err(invalid(format!(
                    "{at} needs one of names, extensions and folder_with"
                )));
            }
        };
        let place = self
            .place
            .map(|place| file_place(at, &place, &offered))
            .transpose()?;
        Ok(PlayerFile {
            id: id(&format!("{at}, id"), self.id)?,
            label: text(&format!("{at}, label"), self.label)?,
            offered,
            optional: self.optional,
            place,
        })
    }
}

fn file_place(at: &str, place: &str, offered: &Offered) -> Result<Place> {
    let bad = || {
        invalid(format!(
            "{at}, place is not a path under home/ or program/: {place:?}"
        ))
    };
    if let Some(at_path) = layer_path(place).filter(|path| !path.path.is_empty()) {
        return Ok(Place::At(at_path));
    }
    let directory = place.strip_suffix('/').ok_or_else(bad)?;
    let directory = layer_path(directory)
        .or_else(|| layer_path(place))
        .ok_or_else(bad)?;
    need(matches!(offered, Offered::Names(_)), || {
        format!("{at}, place is a directory, which goes with names")
    })?;
    Ok(Place::In(directory))
}

impl RawShared {
    fn check(self) -> Result<Shared> {
        let place = layer_path(&self.place)
            .filter(|place| place.layer == Layer::Home && !place.path.is_empty())
            .ok_or_else(|| {
                invalid(format!(
                    "shared.place is not a path under home/: {:?}",
                    self.place
                ))
            })?;
        Ok(Shared {
            id: id("shared.id", self.id)?,
            title: text("shared.title", self.title)?,
            place: place.path,
        })
    }
}

fn actions(raw: Vec<RawAction>) -> Result<Vec<Action>> {
    let actions = numbered("action", raw, |action, at| {
        let count = action.sends.len();
        need((1..=COMBINATION_LIMIT).contains(&count), || {
            format!("{at}, sends is not one to {COMBINATION_LIMIT} buttons")
        })?;
        unique(&action.sends, &format!("{at}, sends has twice the button"))?;
        Ok(Action {
            name: text(&format!("{at}, name"), action.name)?,
            sends: action.sends,
            at: action.at,
        })
    })?;
    let sorted = |action: &Action| {
        let mut sends = action.sends.clone();
        sends.sort_unstable();
        sends
    };
    unique(actions.iter().map(sorted), "two actions send")?;
    unique(
        actions.iter().filter_map(|action| action.at),
        "two actions are at",
    )?;
    Ok(actions)
}

fn words(
    raw: BTreeMap<String, BTreeMap<String, String>>,
    is_app: bool,
) -> Result<BTreeMap<Setting, Words>> {
    raw.into_iter()
        .map(|(name, mut by_value)| {
            let setting = Setting::parse(&name)
                .filter(|&setting| setting != Setting::Player && (is_app || !setting.is_for_apps()))
                .ok_or_else(|| invalid(format!("there is no setting {name:?} to translate")))?;
            let other = by_value.remove("other").ok_or_else(|| {
                invalid(format!("settings.{name} lacks other, for any other value"))
            })?;
            need(
                !by_value
                    .values()
                    .chain([&other])
                    .any(|word| word.contains('\0')),
                || format!("settings.{name} has a null character"),
            )?;
            Ok((setting, Words { by_value, other }))
        })
        .collect()
}

/// What the placeholders of a recipe may name.
struct Scope<'a> {
    files: &'a [PlayerFile],
    is_app: bool,
    drives: bool,
    game_saves: bool,
}

impl Scope<'_> {
    /// Reads a command line; `starts` for the one that starts the program for a player.
    fn exec(&self, at: &str, exec: Vec<String>, starts: bool) -> Result<Vec<Template>> {
        let program = exec
            .first()
            .and_then(|first| first.strip_prefix("{program}/"))
            .is_some_and(|path| is_storable(path) && !path.contains(['{', '}']));
        need(program, || {
            format!("{at} does not start with a program below {{program}}")
        })?;
        exec.iter()
            .map(|argument| {
                let template = self.template(at, argument, starts)?;
                // A name such as `--help` would be an option, also after an empty word.
                let parts = template.parts();
                let starts_with_name = parts.contains(&Part::Setting(Setting::Player))
                    && matches!(parts.first(), Some(Part::Setting(_)));
                need(!starts_with_name, || {
                    format!("{at} has an argument that may start with the player's name")
                })?;
                Ok(template)
            })
            .collect()
    }

    fn template(&self, at: &str, value: &str, starts: bool) -> Result<Template> {
        need(!value.contains('\0'), || {
            format!("{at} has a null character")
        })?;
        let template = Template::parse(value).map_err(|fault| invalid(format!("{at} {fault}")))?;
        for part in template.parts() {
            match part {
                Part::Text(_) | Part::Program | Part::Home => {}
                Part::Drives => need(starts && self.drives, || {
                    format!("{at} has {{drives}}, which it is not given")
                })?,
                Part::Games => need(starts && self.game_saves, || {
                    format!("{at} has {{games}}, which it is not given")
                })?,
                Part::File(id) => {
                    let known = self.files.iter().find(|file| file.id == *id);
                    need(known.is_some_and(|file| file.place.is_none()), || {
                        format!("{at} names {id:?}, which is not a file without a place")
                    })?;
                }
                Part::Setting(setting) => {
                    need(starts, || {
                        format!("{at} has a setting, and is the same for every player")
                    })?;
                    need(self.is_app || !setting.is_for_apps(), || {
                        format!("{at} has a setting that only apps are given")
                    })?;
                }
            }
        }
        Ok(template)
    }
}

fn is_variable(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Whether Hearth, or the service manager, sets the variable.
fn is_reserved(name: &str, has_app_image: bool) -> bool {
    const NAMES: &[&str] = &[
        "CACHE_DIRECTORY",
        "CONFIGURATION_DIRECTORY",
        "CREDENTIALS_DIRECTORY",
        "HOME",
        "INVOCATION_ID",
        "JOURNAL_STREAM",
        "LANG",
        "LOGS_DIRECTORY",
        "MAINPID",
        "MANAGERPID",
        "MEMORY_PRESSURE_WATCH",
        "MEMORY_PRESSURE_WRITE",
        "NOTIFY_SOCKET",
        "PIDFILE",
        "RUNTIME_DIRECTORY",
        "SDL_JOYSTICK_DISABLE_UDEV",
        "STATE_DIRECTORY",
        "WAYLAND_DISPLAY",
    ];
    const PREFIXES: &[&str] = &["HEARTH_", "LISTEN_", "SYSTEMD_", "WATCHDOG_", "XDG_"];
    NAMES.contains(&name)
        || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
        || (has_app_image && name == "APPDIR")
}
