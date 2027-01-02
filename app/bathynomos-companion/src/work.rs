//! What takes time, in threads of its own: looking for games, and making their packages.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use bathynomos_prepare::plugin::{Asked, Chain, ChainError, Made, NoChain, Plugin, RunError};
use bathynomos_prepare::{
    FileName, Found, FoundGame, Identifier, Identity, Interrupt, Order, PackError, PackageError,
    Packer, PatchError, SystemId, search, search_files, title_of_file,
};
use tracing::warn;

use crate::home::home;
use crate::language;

/// What the work uses beside the files of the player.
#[derive(Clone, Debug)]
pub struct Tools {
    /// The program that reads CHD files.
    pub disc_reader: PathBuf,
    /// The folder of the lists of titles.
    pub catalog: PathBuf,
    /// Those that are used: none outside developer mode.
    pub plugins: Vec<Plugin>,
    /// Where plugins work.
    pub work: PathBuf,
    /// That of the player, such as `fr`.
    pub language: String,
}

/// A game to prepare, and what the player changed of it; or what goes with one.
#[derive(Clone, Debug)]
pub struct Game {
    pub source: Source,
    pub identity: Identity,
    /// Its updates, then its add-ons, the newest first.
    pub beside: Vec<Self>,
    pub title: Option<String>,
    pub cover: Option<PathBuf>,
    pub patch: Option<PathBuf>,
}

/// What a game is made of.
#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    Found(Box<FoundGame>),
    Raw(Raw),
}

/// Files that plugins turn into one game.
#[derive(Clone, PartialEq, Debug)]
pub struct Raw {
    pub files: Vec<PathBuf>,
    size: u64,
    /// The chains that can do it, one at least.
    pub ways: Vec<Way>,
    /// The one chosen.
    pub way: usize,
}

/// A chain of plugins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Way {
    ids: Vec<String>,
    /// Their names, in order.
    pub name: String,
    /// Whether files can be added to those of the game.
    pub several: bool,
}

/// A file that a plugin needs and does not have.
#[derive(Clone, PartialEq, Debug)]
pub struct Missing {
    pub plugin: Plugin,
    pub asked: Asked,
    /// How many games need it.
    pub games: usize,
}

/// Why something was not prepared.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// Or a file that goes with it is missing.
    Damaged,
    Encrypted,
    Unknown,
    /// A folder without any.
    NoGame,
    Unreadable,
    Changed,
    AlreadyThere,
    SameGame,
    /// More than a package holds.
    TooManyFiles,
    NoTitle,
    Picture,
    WrongPatch,
    OutputInGame,
    NoRoom,
    NotWritten,
    /// What a plugin says of the file.
    Said(String),
    /// The name of a plugin that did not do its part.
    PluginFailed(String),
    /// The name of a plugin for other computers.
    NotForThisComputer(String),
    /// The name of a plugin that needs another one after it.
    Unfinished(String),
    /// No plugin takes these files for one game.
    NotTogether,
}

/// What the window is told.
#[derive(Debug)]
pub enum Told {
    Found(Box<Candidate>),
    Refused(Refusal),
    /// All that was to be looked at was.
    Looked,
    /// The game at this place is being prepared.
    Started(usize),
    /// How much of this game is done, from 0 to 1.
    Done(f64),
    Packed,
    NotPacked(Trouble),
    /// A file that goes with the game was not prepared.
    LeftOut(String, Trouble),
    /// All of them were dealt with, or the player stopped.
    Ended,
}

#[derive(Debug)]
pub struct Candidate {
    pub game: Game,
    /// The cover found with the game.
    pub cover: Option<Vec<u8>>,
    /// Not one within the folder of another game, which the player may still want by itself.
    pub chosen: bool,
}

/// Something that the player added and that is not a game.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    /// That which was looked at, where the file is.
    pub folder: PathBuf,
    pub file: String,
    /// What the player knows it by: its name, or that of what it holds.
    pub name: String,
    pub trouble: Trouble,
}

impl Refusal {
    /// Whether this was told of `path`, or of something in it.
    pub fn is_of(&self, path: &Path) -> bool {
        let is_the_file = path.file_name().is_some_and(|name| name == &*self.file);
        self.folder.starts_with(path) || is_the_file && path.starts_with(&self.folder)
    }
}

impl Source {
    /// What the name of its file says.
    fn title(&self) -> String {
        match self {
            Self::Found(game) => game.title().to_owned(),
            Self::Raw(raw) => {
                let name = raw.files.first().and_then(|file| file.file_stem());
                title_of_file(&name.unwrap_or_default().to_string_lossy())
            }
        }
    }

    fn file_name(&self) -> String {
        match self {
            Self::Found(game) => game.file_name().file,
            Self::Raw(raw) => raw.files.first().map_or_else(String::new, |it| name_of(it)),
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Self::Found(game) => game.size,
            Self::Raw(raw) => raw.size,
        }
    }

    /// Has the plugins that make `other` make this too, if they can.
    fn follow(&mut self, other: &Self) {
        if let (Self::Raw(raw), Self::Raw(other)) = (self, other)
            && let Some(way) = raw.place_of(&other.ways[other.way])
        {
            raw.way = way;
        }
    }
}

impl Game {
    fn new(source: Source, identity: Identity) -> Self {
        Self {
            source,
            identity,
            beside: Vec::new(),
            title: None,
            cover: None,
            patch: None,
        }
    }

    /// That of the player, of the game itself, or of its file.
    pub fn title(&self) -> String {
        let known = self.title.as_ref().or(self.identity.title.as_ref());
        known.cloned().unwrap_or_else(|| self.source.title())
    }

    /// The title that it has on the sites of the world.
    pub fn title_abroad(&self) -> String {
        let known = self.title.as_ref().or(self.identity.english.as_ref());
        known.cloned().unwrap_or_else(|| self.title())
    }

    /// The id of its system, or nothing when only the plugins will tell.
    pub fn system(&self) -> &str {
        self.identity.system.as_ref().map_or("", SystemId::as_str)
    }

    /// With all that goes with it.
    pub fn size(&self) -> u64 {
        self.parts().map(|part| part.source.size()).sum()
    }

    /// The game, then what goes with it.
    pub fn parts(&self) -> impl Iterator<Item = &Self> {
        iter::once(self).chain(&self.beside)
    }

    /// Whether this is an update or an add-on of `game`.
    pub fn is_for(&self, game: &Self) -> bool {
        self.identity.beside.is_some()
            && game.identity.beside.is_none()
            && self.identity.game.is_some()
            && (self.identity.system, self.identity.game)
                == (game.identity.system, game.identity.game)
    }

    /// Adds what goes with the game, which the same plugins make when they can.
    pub fn take(&mut self, mut beside: Self) {
        beside.source.follow(&self.source);
        self.beside.push(beside);
        self.beside.sort_by_key(|it| {
            let beside = it.identity.beside.as_ref();
            beside.map(|beside| (beside.kind, Reverse(beside.version)))
        });
    }

    /// Makes the game of these files, some of which may have gone with it.
    pub fn join(&mut self, files: Raw) {
        self.beside.retain(|beside| match &beside.source {
            Source::Raw(raw) => !raw.files.iter().all(|file| files.files.contains(file)),
            Source::Found(_) => true,
        });
        self.source = Source::Raw(files);
    }

    /// Chooses another of the chains that make the game, and what goes with it.
    pub fn choose_way(&mut self, way: usize) {
        if let Source::Raw(raw) = &mut self.source {
            raw.way = way.min(raw.ways.len().saturating_sub(1));
        }
        for beside in &mut self.beside {
            beside.source.follow(&self.source);
        }
    }
}

impl Raw {
    pub fn new(files: Vec<PathBuf>, plugins: &[Plugin]) -> Result<Self, NoChain> {
        let chains = Chain::all(plugins, &files)?;
        let language = language::spoken();
        let ways = chains.iter().map(|chain| {
            let names = chain.plugins().iter().map(|it| {
                let manifest = &it.manifest;
                manifest.translated(&manifest.name, &language)
            });
            Way {
                ids: ids(chain),
                name: names.collect::<Vec<_>>().join(" + "),
                several: chain.takes_several(),
            }
        });
        let sizes = files.iter().filter_map(|file| fs::metadata(file).ok());
        Ok(Self {
            size: sizes.map(|file| file.len()).sum(),
            ways: ways.collect(),
            way: 0,
            files,
        })
    }

    /// The same with more files.
    pub fn with(&self, more: Vec<PathBuf>, plugins: &[Plugin]) -> Result<Self, NoChain> {
        let mut files = self.files.clone();
        for file in more {
            if !files.contains(&file) {
                files.push(file);
            }
        }
        let mut joined = Self::new(files, plugins)?;
        // The chain chosen stays, unless it does not take them.
        joined.way = joined.place_of(&self.ways[self.way]).unwrap_or_default();
        Ok(joined)
    }

    /// The place here of the chain of these plugins.
    fn place_of(&self, way: &Way) -> Option<usize> {
        self.ways.iter().position(|own| own.ids == way.ids)
    }

    /// The chain chosen, if its plugins are still there.
    fn chain<'a>(&self, plugins: &'a [Plugin]) -> Option<Chain<'a>> {
        let way = self.ways.get(self.way)?;
        let chains = Chain::all(plugins, &self.files).ok()?;
        chains.into_iter().find(|chain| ids(chain) == way.ids)
    }
}

fn ids(chain: &Chain<'_>) -> Vec<String> {
    let plugins = chain.plugins().iter();
    plugins.map(|it| it.manifest.id.clone()).collect()
}

/// The files that plugins need for these games and do not have.
pub fn missing<'a>(games: impl Iterator<Item = &'a Game>, plugins: &[Plugin]) -> Vec<Missing> {
    let mut all: Vec<Missing> = Vec::new();
    for game in games {
        for (plugin, asked) in lacks(game, plugins) {
            let known = all
                .iter_mut()
                .find(|it| it.plugin.manifest.id == plugin.manifest.id && it.asked == *asked);
            match known {
                Some(known) => known.games += 1,
                None => all.push(Missing {
                    plugin: plugin.clone(),
                    asked: asked.clone(),
                    games: 1,
                }),
            }
        }
    }
    all
}

/// The files that plugins need for this game and do not have.
pub fn lacks<'a>(game: &Game, plugins: &'a [Plugin]) -> Vec<(&'a Plugin, &'a Asked)> {
    let mut lacking: Vec<(&Plugin, &Asked)> = Vec::new();
    for part in game.parts() {
        let Source::Raw(raw) = &part.source else {
            continue;
        };
        let chain = raw.chain(plugins);
        for plugin in chain.iter().flat_map(|chain| chain.plugins()) {
            let asked = plugin.manifest.files.iter();
            for asked in asked.filter(|asked| asked.required && plugin.file(asked).is_none()) {
                // What goes with the game needs the same.
                if !lacking.iter().any(|(_, known)| ptr::eq(*known, asked)) {
                    lacking.push((plugin, asked));
                }
            }
        }
    }
    lacking
}

/// Looks for the games in `paths`.
pub fn look(
    paths: Vec<PathBuf>,
    tools: Tools,
    interrupt: Arc<Interrupt>,
    tell: impl Fn(Told) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().name("look".into()).spawn(move || {
        let mut looker = Looker {
            tools: &tools,
            identifier: Identifier::new(&tools.catalog, &tools.language),
            interrupt: &interrupt,
            tell: &tell,
        };
        // A folder is read once for all the files of it that the player chose.
        let mut files: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for path in &paths {
            match fs::canonicalize(path) {
                Ok(path) if path.is_dir() => looker.in_folder(&path),
                Ok(path) => {
                    let folder = path.parent().unwrap_or(&path).to_owned();
                    files.entry(folder).or_default().push(path);
                }
                Err(error) => looker.unreadable(path, &error),
            }
        }
        for (folder, files) in files {
            looker.in_files(&folder, &files);
        }
        tell(Told::Looked);
    })
}

struct Looker<'a> {
    tools: &'a Tools,
    identifier: Identifier,
    interrupt: &'a Interrupt,
    tell: &'a dyn Fn(Told),
}

impl Looker<'_> {
    /// The extensions that plugins take.
    fn listed(&self) -> Vec<&str> {
        let plugins = self.tools.plugins.iter();
        let extensions = plugins.flat_map(|plugin| plugin.manifest.extensions());
        extensions.map(String::as_str).collect()
    }

    fn in_folder(&mut self, folder: &Path) {
        let reader = &self.tools.disc_reader;
        match search(folder, &self.listed(), reader, self.interrupt) {
            Ok(Some(found)) => {
                if !self.tell_all(folder, found) {
                    self.refuse(folder, name_of(folder), Trouble::NoGame);
                }
            }
            // The player stopped.
            Ok(None) => {}
            Err(error) => self.unreadable(folder, &error),
        }
    }

    fn in_files(&mut self, folder: &Path, files: &[PathBuf]) {
        let reader = &self.tools.disc_reader;
        match search_files(folder, files, &self.listed(), reader, self.interrupt) {
            Ok(Some(mut found)) => {
                let is_refused = |file: &PathBuf| {
                    let name = name_of(file);
                    found.refused.iter().any(|it| it.file.file == name)
                };
                let (listed, unplugged): (Vec<_>, Vec<_>) = found
                    .listed
                    .iter()
                    .cloned()
                    .partition(|file| is_refused(file) || self.is_for_plugin(file));
                found.listed = listed;
                for file in found.unknown.iter().chain(&unplugged) {
                    self.refuse(folder, name_of(file), Trouble::Unknown);
                }
                self.tell_all(folder, found);
            }
            // The player stopped.
            Ok(None) => {}
            Err(error) => {
                for file in files {
                    self.unreadable(file, &error);
                }
            }
        }
    }

    /// Whether a plugin has something to say of this file, which has an extension of its own.
    fn is_for_plugin(&self, file: &Path) -> bool {
        let made = Raw::new(vec![file.to_owned()], &self.tools.plugins);
        !matches!(made, Err(NoChain::NoPlugin))
    }

    fn unreadable(&self, path: &Path, error: &io::Error) {
        warn!(path = %path.display(), %error, "cannot be read");
        let folder = path.parent().unwrap_or(path);
        self.refuse(folder, name_of(path), Trouble::Unreadable);
    }

    fn refuse(&self, folder: &Path, file: String, trouble: Trouble) {
        (self.tell)(Told::Refused(Refusal {
            folder: folder.to_owned(),
            name: file.clone(),
            file,
            trouble,
        }));
    }

    /// Tells what was found in `folder`, and whether there was anything.
    fn tell_all(&mut self, folder: &Path, found: Found) -> bool {
        let mut anything = false;
        let within = found.within.into_iter().map(|game| (game, false));
        let games = found.games.into_iter().map(|game| (game, true));
        for (game, chosen) in games.chain(within) {
            let cover = game.read_cover();
            let identity = self.identifier.game(&game, self.interrupt);
            (self.tell)(Told::Found(Box::new(Candidate {
                game: Game::new(Source::Found(Box::new(game)), identity),
                cover,
                chosen,
            })));
            anything = true;
        }
        // What the tool refuses may be for a plugin, which then has the last word.
        let mut settled = HashSet::new();
        for file in found.listed {
            let name = name_of(&file);
            match Raw::new(vec![file], &self.tools.plugins) {
                Ok(raw) => {
                    let identity = self.identifier.file(&raw.files[0]);
                    (self.tell)(Told::Found(Box::new(Candidate {
                        game: Game::new(Source::Raw(raw), identity),
                        cover: None,
                        chosen: true,
                    })));
                }
                Err(NoChain::NoPlugin) => continue,
                Err(why) => self.refuse(folder, name.clone(), no_chain(why)),
            }
            settled.insert(name);
            anything = true;
        }
        for refused in found.refused {
            let FileName { file, entry } = refused.file;
            if entry.is_none() && settled.contains(&file) {
                continue;
            }
            (self.tell)(Told::Refused(Refusal {
                folder: folder.to_owned(),
                name: entry.unwrap_or_else(|| file.clone()),
                file,
                trouble: source(refused.reason),
            }));
            anything = true;
        }
        anything
    }
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Makes the packages of `games` in the folder `output`.
pub fn prepare(
    games: Vec<Game>,
    output: PathBuf,
    mut tools: Tools,
    interrupt: Arc<Interrupt>,
    tell: impl Fn(Told) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("prepare".into())
        .spawn(move || {
            let _held = home().and_then(|home| {
                let held = home.hold_plugins(&interrupt)?;
                // An update may just have replaced one.
                tools.plugins = home.used_plugins();
                Some(held)
            });
            let parts = || games.iter().flat_map(Game::parts);
            let sources: Vec<_> = parts()
                .filter_map(|game| match &game.source {
                    Source::Found(found) => Some(FoundGame::clone(found)),
                    Source::Raw(_) => None,
                })
                .collect();
            let mut packer =
                Packer::new(&output, &tools.disc_reader, &tools.catalog, false, &sources);
            for game in parts() {
                if let Source::Raw(raw) = &game.source {
                    packer.spare(&raw.files);
                }
            }
            for (place, game) in games.iter().enumerate() {
                if interrupt.get().is_some() {
                    break;
                }
                tell(Told::Started(place));
                let mut progress = Progress {
                    told: 0,
                    before: 0,
                    size: game.source.size(),
                    all: game.size(),
                    tell: &tell,
                };
                match make(&mut packer, game, &tools, &interrupt, &mut progress) {
                    Ok(()) => tell(Told::Packed),
                    Err(Failure::Stopped) => break,
                    Err(Failure::Trouble(trouble)) => tell(Told::NotPacked(trouble)),
                }
                // The game may have been prepared before, without them.
                for beside in &game.beside {
                    progress.go_on_to(beside.source.size());
                    match make(&mut packer, beside, &tools, &interrupt, &mut progress) {
                        Ok(()) => {}
                        Err(Failure::Stopped) => break,
                        Err(Failure::Trouble(trouble)) => {
                            tell(Told::LeftOut(beside.source.file_name(), trouble));
                        }
                    }
                }
            }
            tell(Told::Ended);
        })
}

/// Tells how much of a game is done.
struct Progress<'a> {
    told: u64,
    /// The bytes of its files that are done, those of the one that is worked on, and all.
    before: u64,
    size: u64,
    all: u64,
    tell: &'a dyn Fn(Told),
}

impl Progress<'_> {
    /// The next file, of `size` bytes, is worked on.
    fn go_on_to(&mut self, size: u64) {
        self.before += self.size;
        self.size = size;
    }

    /// `share` of this file is done.
    fn show(&mut self, share: f64) {
        let share = (self.before as f64 + share * self.size as f64) / self.all.max(1) as f64;
        // The window has no use for more than a change that can be seen.
        let thousandths = (share * 1000.0) as u64;
        if thousandths != self.told {
            self.told = thousandths;
            (self.tell)(Told::Done(share));
        }
    }
}

/// Why a game was not prepared.
enum Failure {
    /// By the player.
    Stopped,
    Trouble(Trouble),
}

impl From<PackError> for Failure {
    fn from(error: PackError) -> Self {
        if matches!(error, PackError::Stopped) {
            return Self::Stopped;
        }
        warn!(%error, "not prepared");
        Self::Trouble(trouble(&error))
    }
}

impl From<ChainError> for Failure {
    fn from(error: ChainError) -> Self {
        if let ChainError::Stopped = error {
            return Self::Stopped;
        }
        warn!(%error, "not prepared");
        Self::Trouble(match error {
            ChainError::Work(error) => output(&error),
            ChainError::Input(_) => Trouble::Unreadable,
            ChainError::Run {
                error: RunError::Said(sentence),
                ..
            } => Trouble::Said(sentence),
            ChainError::Run { plugin, .. }
            | ChainError::Changed(plugin)
            | ChainError::Tree { plugin, .. }
            | ChainError::Lacks { plugin, .. }
            | ChainError::Unknown { plugin, .. }
            | ChainError::Refused { plugin, .. }
            | ChainError::NotOneGame(plugin) => Trouble::PluginFailed(plugin),
            ChainError::Stopped => return Self::Stopped,
        })
    }
}

fn make(
    packer: &mut Packer,
    game: &Game,
    tools: &Tools,
    interrupt: &Interrupt,
    progress: &mut Progress<'_>,
) -> Result<(), Failure> {
    let raw = match &game.source {
        Source::Found(found) => {
            return pack(packer, found, game, interrupt, &mut |share| {
                progress.show(share);
            });
        }
        Source::Raw(raw) => raw,
    };
    let chain = raw
        .chain(&tools.plugins)
        .ok_or(Failure::Trouble(Trouble::Unknown))?;
    // Half of the work is that of the plugins.
    let Made {
        game: found,
        additions,
        proposal,
        ..
    } = &chain.run(
        &raw.files,
        &tools.work,
        &tools.language,
        &tools.disc_reader,
        interrupt,
        &mut |share| progress.show(share / 2.0),
    )?;
    let parts = additions.len() + usize::from(found.is_some());
    let mut show = |part: usize, share: f64| {
        progress.show(0.5 + (part as f64 + share) / parts as f64 / 2.0);
    };
    if let Some(found) = found {
        // What the list showed, or else what the game says now that it can be read.
        let known = game.title.as_ref().or(game.identity.title.as_ref());
        let title = known.cloned().or_else(|| {
            let mut identifier = Identifier::new(&tools.catalog, &tools.language);
            identifier.game(found, interrupt).title
        });
        let title = title.or_else(|| proposal.title.clone());
        let named = Game {
            title: Some(title.unwrap_or_else(|| game.source.title())),
            cover: game.cover.clone().or_else(|| proposal.cover.clone()),
            ..game.clone()
        };
        pack(packer, found, &named, interrupt, &mut |share| {
            show(0, share);
        })?;
    }
    let first = parts - additions.len();
    for (part, addition) in additions.iter().enumerate() {
        packer.copy(addition, interrupt, &mut |done, total| {
            show(first + part, done as f64 / total.max(1) as f64);
        })?;
    }
    Ok(())
}

fn pack(
    packer: &mut Packer,
    found: &FoundGame,
    game: &Game,
    interrupt: &Interrupt,
    show: &mut dyn FnMut(f64),
) -> Result<(), Failure> {
    let mut progress = |done: u64, total: u64| show(done as f64 / total.max(1) as f64);
    let order = Order {
        game: found,
        title: game
            .title
            .as_ref()
            .or(game.identity.title.as_ref())
            .map(String::as_str),
        cover: game.cover.as_deref(),
        patch: game.patch.as_deref(),
    };
    match packer.pack(order, interrupt, &mut progress) {
        // The drive takes these as they are.
        Err(PackError::Installer | PackError::GoesWithAGame) => {
            packer.copy(found, interrupt, &mut progress)?;
        }
        packed => {
            packed?;
        }
    }
    Ok(())
}

pub fn no_chain(why: NoChain) -> Trouble {
    match why {
        NoChain::NoPlugin => Trouble::Unknown,
        NoChain::NotTogether => Trouble::NotTogether,
        NoChain::NotForThisComputer(plugin) => Trouble::NotForThisComputer(plugin),
        NoChain::Unfinished(plugin) => Trouble::Unfinished(plugin),
    }
}

fn source(reason: PackageError) -> Trouble {
    match reason {
        PackageError::Damaged => Trouble::Damaged,
        PackageError::Encrypted => Trouble::Encrypted,
        PackageError::Unreadable => Trouble::Unreadable,
        PackageError::NotRecognised | PackageError::NeedsNewerBathynomos => Trouble::Unknown,
    }
}

fn trouble(error: &PackError) -> Trouble {
    match error {
        PackError::Source(reason) => source(*reason),
        PackError::Game(_) => Trouble::Unreadable,
        PackError::Changed => Trouble::Changed,
        PackError::TooManyFiles => Trouble::TooManyFiles,
        PackError::NoTitle => Trouble::NoTitle,
        PackError::Cover(_) => Trouble::Picture,
        PackError::Patch(PatchError::Game(_)) => Trouble::Unreadable,
        PackError::Patch(PatchError::Output(error)) => output(error),
        PackError::Patch(_)
        | PackError::NotPatchable
        | PackError::CompressedDisc
        | PackError::InstallableTitle
        | PackError::GoesWithAGame
        | PackError::Installer => Trouble::WrongPatch,
        PackError::OutputInGame => Trouble::OutputInGame,
        PackError::Output(error) => output(error),
        PackError::NotReadBack | PackError::Stopped => Trouble::NotWritten,
        PackError::AlreadyThere(_) => Trouble::AlreadyThere,
        PackError::SameGame(_) => Trouble::SameGame,
    }
}

fn output(error: &io::Error) -> Trouble {
    match error.kind() {
        io::ErrorKind::StorageFull => Trouble::NoRoom,
        _ => Trouble::NotWritten,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::sync::mpsc;

    use bathynomos_prepare::{Beside, GameNumber, Kind};

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn tools() -> Tools {
        Tools {
            disc_reader: PathBuf::from("none"),
            catalog: PathBuf::from("none"),
            plugins: Vec::new(),
            work: PathBuf::from("none"),
            language: "en".to_owned(),
        }
    }

    /// What is told of the games in `folder`, until the end.
    fn looked_in(folder: &Path, tools: Tools) -> Result<Vec<Told>, Box<dyn Error>> {
        let (tell, told) = mpsc::channel();
        look(vec![folder.to_owned()], tools, Arc::default(), move |it| {
            // The test ended.
            let _ = tell.send(it);
        })?;
        Ok(told.iter().collect())
    }

    /// What is told while `games` are prepared in `output`, until the end.
    fn prepared(
        games: Vec<Game>,
        output: &Path,
        interrupt: Interrupt,
    ) -> Result<Vec<Told>, Box<dyn Error>> {
        let (tell, told) = mpsc::channel();
        prepare(
            games,
            output.to_owned(),
            tools(),
            Arc::new(interrupt),
            move |it| {
                // The test ended.
                let _ = tell.send(it);
            },
        )?;
        Ok(told.iter().collect())
    }

    fn games(told: Vec<Told>) -> Vec<Game> {
        let found = told.into_iter().filter_map(|told| match told {
            Told::Found(found) => Some(found.game),
            _ => None,
        });
        found.collect()
    }

    #[test]
    fn games_are_found_and_prepared() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        fs::write(folder.path().join("Quest.gba"), b"quest")?;
        fs::write(folder.path().join("Star.gba"), b"star")?;
        fs::write(folder.path().join("noise.iso"), b"no disc")?;

        let told = looked_in(folder.path(), tools())?;
        assert!(matches!(told.last(), Some(Told::Looked)));
        let refused = told.iter().filter_map(|told| match told {
            Told::Refused(it) => Some((it.name.as_str(), it.trouble.clone())),
            _ => None,
        });
        assert_eq!(
            refused.collect::<Vec<_>>(),
            [("noise.iso", Trouble::Unknown)]
        );

        let mut games = games(told);
        assert_eq!(games.len(), 2);
        games[0].title = Some("The Long Quest".to_owned());
        let told = prepared(games.clone(), output.path(), Interrupt::new())?;
        let packed = told.iter().filter(|told| matches!(told, Told::Packed));
        assert_eq!(packed.count(), 2);
        assert!(matches!(told.last(), Some(Told::Ended)));
        assert_eq!(fs::read_dir(output.path())?.count(), 2);
        assert!(output.path().join("The Long Quest.bathynomos").is_file());

        let told = prepared(games, output.path(), Interrupt::new())?;
        let there = |told: &&Told| matches!(told, Told::NotPacked(Trouble::AlreadyThere));
        assert_eq!(told.iter().filter(there).count(), 2);
        Ok(())
    }

    #[test]
    fn nothing_is_prepared_once_the_player_stopped() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        fs::write(folder.path().join("Quest.gba"), b"quest")?;
        let games = games(looked_in(folder.path(), tools())?);
        let interrupt = Interrupt::new();
        interrupt.stop();
        let told = prepared(games, output.path(), interrupt)?;
        assert!(matches!(told[..], [Told::Ended]));
        assert_eq!(fs::read_dir(output.path())?.count(), 0);
        Ok(())
    }

    /// A plugin that takes files named `.old`, and needs a list.
    fn plugin(folder: &Path, several: bool) -> Result<Plugin, Box<dyn Error>> {
        let system = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        fs::write(folder.join("plugin.exe"), b"")?;
        let manifest = format!(
            r#"
            format = 1
            id = "old-games"
            name = "Old games"
            version = "1"
            gives = "game"
            [takes]
            files = ["old"]
            several = {several}
            [exec]
            {system} = ["{{plugin_dir}}/plugin.exe"]
            [[files]]
            id = "names"
            label = "Names"
            required = true
            "#
        );
        fs::write(folder.join("plugin.toml"), manifest)?;
        Ok(Plugin::in_folder(folder)?)
    }

    #[test]
    fn files_for_a_plugin_are_games_that_wait_for_what_it_needs() -> TestResult {
        let folder = tempfile::tempdir()?;
        let here = tempfile::tempdir()?;
        for name in ["Quest (1).old", "Quest (2).old", "notes.txt"] {
            fs::write(folder.path().join(name), b"old")?;
        }
        let tools = Tools {
            plugins: vec![plugin(here.path(), true)?],
            ..tools()
        };
        let games = games(looked_in(folder.path(), tools.clone())?);
        let titles: Vec<_> = games.iter().map(|game| game.title()).collect();
        assert_eq!(titles, ["Quest", "Quest"]);

        let needed = missing(games.iter(), &tools.plugins);
        assert_eq!(needed.len(), 1);
        assert_eq!(needed[0].games, 2);
        let mut given = needed[0].plugin.clone();
        given.give(&needed[0].asked, Some(folder.path().join("notes.txt")));
        assert_eq!(missing(games.iter(), &[given]), []);

        let Source::Raw(raw) = &games[0].source else {
            return Err("found without the plugin".into());
        };
        assert!(raw.ways[0].several);
        let second = folder.path().join("Quest (2).old");
        assert_eq!(raw.with(vec![second], &tools.plugins)?.files.len(), 2);
        let notes = folder.path().join("notes.txt");
        assert_eq!(
            raw.with(vec![notes], &tools.plugins),
            Err(NoChain::NoPlugin)
        );
        Ok(())
    }

    #[test]
    fn what_is_no_game_is_told_once_until_it_is_looked_at_again() -> TestResult {
        let folder = tempfile::tempdir()?;
        let folder = fs::canonicalize(folder.path())?;
        let empty = folder.join("empty");
        fs::create_dir(&empty)?;
        for (name, data) in [("Quest.gba", "quest"), ("a.txt", "a"), ("b.txt", "b")] {
            fs::write(folder.join(name), data)?;
        }
        let paths = ["Quest.gba", "a.txt", "b.txt", "empty", "gone"];
        let (tell, told) = mpsc::channel();
        let paths = paths.map(|name| folder.join(name)).to_vec();
        look(paths, tools(), Arc::default(), move |it| {
            // The test ended.
            let _ = tell.send(it);
        })?;
        let told: Vec<_> = told.iter().collect();
        let refused: Vec<_> = told
            .iter()
            .filter_map(|told| match told {
                Told::Refused(refusal) => Some(refusal),
                _ => None,
            })
            .collect();
        let names = refused.iter().map(|it| (&*it.name, it.trouble.clone()));
        assert_eq!(
            names.collect::<Vec<_>>(),
            [
                ("empty", Trouble::NoGame),
                ("gone", Trouble::Unreadable),
                ("a.txt", Trouble::Unknown),
                ("b.txt", Trouble::Unknown),
            ]
        );
        let again = |path: &Path| refused.iter().filter(|it| it.is_of(path)).count();
        assert_eq!(again(&folder), 4);
        assert_eq!(again(&empty), 1);
        assert_eq!(again(&folder.join("a.txt")), 1);
        assert_eq!(games(told).len(), 1);
        Ok(())
    }

    #[test]
    fn what_goes_with_a_game_is_kept_with_it() -> TestResult {
        let number = |game| Some(GameNumber(game));
        let of = |name: &str, game, beside: Option<(Kind, u16)>| {
            let raw = Raw {
                files: vec![PathBuf::from(name)],
                size: 10,
                ways: ["a", "b"].map(way).to_vec(),
                way: 0,
            };
            let identity = Identity {
                system: Some(SystemId::N3ds),
                game: number(game),
                beside: beside.map(|(kind, version)| Beside {
                    kind,
                    version,
                    shown_version: version.to_string(),
                }),
                ..Identity::default()
            };
            Game::new(Source::Raw(raw), identity)
        };
        let mut game = of("0004000000000001 Quest (E).legit.cia", 1, None);
        assert_eq!(game.title(), "Quest");
        assert!(!of("other", 1, None).is_for(&game));
        assert!(!of("update", 2, Some((Kind::Update, 1))).is_for(&game));
        game.choose_way(1);
        for (name, kind, version) in [
            ("add-on", Kind::AddOn, 1),
            ("old", Kind::Update, 1),
            ("new", Kind::Update, 2),
        ] {
            let beside = of(name, 1, Some((kind, version)));
            assert!(beside.is_for(&game));
            assert!(!game.is_for(&beside));
            game.take(beside);
        }
        let names: Vec<_> = game.parts().skip(1).map(Game::title).collect();
        assert_eq!(names, ["new", "old", "add-on"]);
        assert_eq!(game.size(), 40);
        // The same plugins make all of it.
        let ways = |game: &Game| -> Vec<_> {
            let parts = game.parts().map(|part| match &part.source {
                Source::Raw(raw) => raw.way,
                Source::Found(_) => usize::MAX,
            });
            parts.collect()
        };
        assert_eq!(ways(&game), [1; 4]);
        game.choose_way(0);
        assert_eq!(ways(&game), [0; 4]);
        Ok(())
    }

    #[test]
    fn a_game_is_prepared_with_its_update() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        let content = bathynomos_test_n3ds::program(1);
        for (name, kind) in [
            ("1.cia", bathynomos_test_n3ds::GAME),
            ("2.cia", bathynomos_test_n3ds::UPDATE),
        ] {
            let title = bathynomos_test_n3ds::Title {
                kind,
                game: 1,
                version: 1,
                contents: &[(0, &content)],
                absent: &[],
                name: Some("Star Quest"),
                encrypted: false,
            };
            fs::write(folder.path().join(name), title.build())?;
        }
        let found = games(looked_in(folder.path(), tools())?);
        let (mut parts, mut games): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|game| game.identity.beside.is_some());
        games[0].take(parts.remove(0));

        let told = prepared(games.clone(), output.path(), Interrupt::new())?;
        assert!(
            !told
                .iter()
                .any(|told| matches!(told, Told::NotPacked(_) | Told::LeftOut(..)))
        );
        let mut shares = told.iter().filter_map(|told| match told {
            Told::Done(share) => Some(*share),
            _ => None,
        });
        assert!(shares.clone().is_sorted());
        assert_eq!(shares.next_back(), Some(1.0));
        assert!(output.path().join("Star Quest.bathynomos").is_file());
        assert!(output.path().join("2.cia").is_file());

        // The update that is new goes there, even if the game was there before.
        fs::remove_file(output.path().join("2.cia"))?;
        let told = prepared(games.clone(), output.path(), Interrupt::new())?;
        let there = |told: &Told| matches!(told, Told::NotPacked(Trouble::AlreadyThere));
        assert!(told.iter().any(there));
        assert!(output.path().join("2.cia").is_file());
        let told = prepared(games, output.path(), Interrupt::new())?;
        let left_out = told.iter().find_map(|told| match told {
            Told::LeftOut(file, Trouble::AlreadyThere) => Some(file.as_str()),
            _ => None,
        });
        assert_eq!(left_out, Some("2.cia"));
        Ok(())
    }

    fn way(id: &str) -> Way {
        Way {
            ids: vec![id.to_owned()],
            name: id.to_owned(),
            several: false,
        }
    }

    #[test]
    fn the_plugin_chosen_stays_when_files_are_added() -> TestResult {
        let folder = tempfile::tempdir()?;
        let here = [tempfile::tempdir()?, tempfile::tempdir()?];
        let mut plugins = vec![plugin(here[0].path(), true)?, plugin(here[1].path(), true)?];
        plugins[1].manifest.id = "other".to_owned();
        let files = ["1.old", "2.old"].map(|name| folder.path().join(name));
        for file in &files {
            fs::write(file, b"old")?;
        }
        let [first, second] = files;
        let mut raw = Raw::new(vec![first], &plugins)?;
        assert_eq!(raw.ways.len(), 2);
        raw.way = 1;
        assert_eq!(raw.with(vec![second], &plugins)?.way, 1);
        Ok(())
    }
}
