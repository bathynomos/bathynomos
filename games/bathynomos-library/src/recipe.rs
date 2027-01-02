//! Reading `.bathynomos-recipe` files: ZIP archives that hold a recipe, its cover or the manifest
//! of its engine, and a few files of its own (`protocols/recipe.md`).

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use bathynomos_games::{
    ENGINE_MANIFEST, Engine, ManifestError, PlayerEngine, PlayerEngineDirs, is_storable,
};
use bathynomos_recipe::{
    EngineRecipe, Layer, LayerPath, Processor, RECIPE, Recipe, RecipeError, Text, is_of_an_engine,
};
use sha2::{Digest, Sha256};

use crate::cover::{ArtFormat, COVER_LIMIT};
use crate::files::go_together;
use crate::format::known_extensions;
use crate::package::{self, Archive, MANIFEST_LIMIT, PackageError};
use crate::player_engines;
use crate::scan::Reason;

/// Largest recipe file, in bytes, and largest total of what it holds.
pub(crate) const FILE_LIMIT: u64 = 16 * 1024 * 1024;
pub(crate) const CONTENT_LIMIT: u64 = 64 * 1024 * 1024;

/// Largest `recipe.toml` read, in bytes.
pub(crate) const TEXT_LIMIT: u64 = 256 * 1024;

/// Why a recipe file is refused. The sentences are for its author.
#[derive(Debug, thiserror::Error)]
pub enum RecipeFileError {
    #[error("cannot be read: {0}")]
    Io(#[from] io::Error),
    #[error("is not an archive that BathynomOS reads, or is damaged")]
    Archive,
    #[error("the drive cannot be read")]
    Unreadable,
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    #[error("{ENGINE_MANIFEST}: {0}")]
    Engine(ManifestError),
    #[error("{0}")]
    Content(String),
    #[error("its programs are not for the processor of this console")]
    OtherProcessor,
}

impl From<PackageError> for RecipeFileError {
    fn from(error: PackageError) -> Self {
        match error {
            PackageError::Unreadable => Self::Unreadable,
            _ => Self::Archive,
        }
    }
}

fn refuse<T>(message: impl Into<String>) -> Result<T, RecipeFileError> {
    Err(RecipeFileError::Content(message.into()))
}

impl From<RecipeFileError> for Reason {
    fn from(error: RecipeFileError) -> Self {
        match error {
            RecipeFileError::Io(_) | RecipeFileError::Unreadable => Self::Unreadable,
            RecipeFileError::Archive => Self::Damaged,
            RecipeFileError::Recipe(RecipeError::NewerFormat(_)) => Self::NeedsNewerBathynomos,
            RecipeFileError::Engine(error) => player_engines::refusal(&error).into(),
            RecipeFileError::OtherProcessor => Self::NotForThisConsole,
            RecipeFileError::Recipe(_) | RecipeFileError::Content(_) => Self::NotRecognised,
        }
    }
}

/// A recipe file, open. What it holds is checked when its recipe is read.
pub(crate) struct RecipeFile {
    /// Its `recipe.toml`.
    pub text: String,
    pub archive: Archive,
    /// Its bytes.
    size: u64,
}

impl RecipeFile {
    pub(crate) fn open(path: &Path) -> Result<Self, RecipeFileError> {
        let size = fs::metadata(path)?.len();
        let mut archive = package::open(path)?;
        let text = read_text(&mut archive, RECIPE, TEXT_LIMIT)?;
        Ok(Self {
            text,
            archive,
            size,
        })
    }

    /// The recipe of a game or an app, once everything in the file is checked.
    pub(crate) fn program(&mut self) -> Result<Recipe, RecipeFileError> {
        let recipe = Recipe::parse(&self.text)?;
        self.check_entries(|name| match layer_file(name) {
            Some(path) if recipe.meets_shared(&path) => {
                Err(format!("{name:?} is in the way of shared.place"))
            }
            Some(_) => Ok(()),
            None if name == RECIPE || recipe.cover.as_deref() == Some(name) => Ok(()),
            None => Err(useless(name)),
        })?;
        if let Some(cover) = &recipe.cover {
            let format = ArtFormat::of_name(cover);
            let image = read_entry(&mut self.archive, cover, COVER_LIMIT)?;
            if !format.is_some_and(|format| format.accepts(&image)) {
                return refuse(
                    "the cover is not a still PNG or JPEG image of at most 4,096 pixels",
                );
            }
        }
        Ok(recipe)
    }

    /// The same, with the downloads for this console alone.
    pub(crate) fn program_here(&mut self) -> Result<Recipe, RecipeFileError> {
        let recipe = self.program()?.on(Processor::HERE);
        recipe.ok_or(RecipeFileError::OtherProcessor)
    }

    /// Whether it says that it is the recipe of an engine, whatever else is wrong with it.
    pub(crate) fn is_of_an_engine(&self) -> bool {
        is_of_an_engine(&self.text)
    }

    /// The recipe of an engine that would be in `dirs`, and the engine as its manifest says,
    /// once everything in the file is checked.
    pub(crate) fn engine(
        &mut self,
        dirs: &PlayerEngineDirs,
    ) -> Result<(EngineRecipe, Engine), RecipeFileError> {
        let recipe = EngineRecipe::parse(&self.text)?;
        self.check_entries(|name| {
            let is_taken = match layer_file(name) {
                Some(file) => file.layer == Layer::Program && !hides_manifest(&file.path),
                None => matches!(name, RECIPE | ENGINE_MANIFEST),
            };
            is_taken.then_some(()).ok_or_else(|| useless(name))
        })?;
        let engine = Engine::parse_player(&self.manifest()?, dirs, &known_extensions())
            .map_err(RecipeFileError::Engine)?;
        if engine.id() != recipe.id {
            return refuse(format!(
                "the recipe and {ENGINE_MANIFEST} have different ids"
            ));
        }
        if engine.player().map(PlayerEngine::name) != Some(&recipe.title) {
            return refuse(format!(
                "the title of the recipe is not the name in {ENGINE_MANIFEST}"
            ));
        }
        Ok((recipe, engine))
    }

    /// The same, with the downloads for this console alone.
    pub(crate) fn engine_here(
        &mut self,
        dirs: &PlayerEngineDirs,
    ) -> Result<(EngineRecipe, Engine), RecipeFileError> {
        let (recipe, engine) = self.engine(dirs)?;
        let recipe = recipe.on(Processor::HERE);
        Ok((recipe.ok_or(RecipeFileError::OtherProcessor)?, engine))
    }

    /// The text of the manifest of its engine.
    pub(crate) fn manifest(&mut self) -> Result<String, RecipeFileError> {
        read_text(&mut self.archive, ENGINE_MANIFEST, MANIFEST_LIMIT)
    }

    /// The files that go over the program: the place of each in the archive, and where it
    /// goes.
    pub(crate) fn own_files(&self) -> Vec<(usize, LayerPath)> {
        (0..self.archive.len())
            .filter_map(|index| {
                let name = self.archive.name_for_index(index)?.ok()?;
                Some((index, layer_file(&name)?))
            })
            .collect()
    }

    /// Checks that every entry is a whole file that the recipe `takes`, by its name, and that
    /// the console can keep them together. Each is unpacked: the size an archive declares may
    /// be another.
    fn check_entries(
        &mut self,
        takes: impl Fn(&str) -> Result<(), String>,
    ) -> Result<(), RecipeFileError> {
        if self.size > FILE_LIMIT {
            return refuse("the file is over 16 MiB");
        }
        let mut left = CONTENT_LIMIT;
        let mut paths = Vec::new();
        for index in 0..self.archive.len() {
            let mut entry = self.archive.by_index(index).map_err(package::from_zip)?;
            let name = entry.name().map_err(package::from_zip)?.into_owned();
            if !is_storable(&name) || package::check_readable(&entry).is_err() {
                return refuse(format!("{name:?} is not a plain file with a plain path"));
            }
            takes(&name).map_err(RecipeFileError::Content)?;
            let read = io::copy(&mut (&mut entry).take(left + 1), &mut io::sink());
            left = match left.checked_sub(read.map_err(package::from_io)?) {
                Some(left) => left,
                None => return refuse("the files are over 64 MiB in all"),
            };
            paths.push(name);
        }
        if !go_together(paths.iter().map(String::as_str)) {
            return refuse("a file has the path of another, but for its case, or is below it");
        }
        Ok(())
    }
}

/// A recipe of any type.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AnyRecipe {
    Program(Box<Recipe>),
    Engine(Box<EngineRecipe>),
}

impl AnyRecipe {
    pub fn id(&self) -> &str {
        match self {
            Self::Program(recipe) => &recipe.id,
            Self::Engine(recipe) => &recipe.id,
        }
    }

    pub fn processors(&self) -> &[Processor] {
        match self {
            Self::Program(recipe) => &recipe.processors,
            Self::Engine(recipe) => &recipe.processors,
        }
    }

    pub fn revision(&self) -> u64 {
        match self {
            Self::Program(recipe) => recipe.revision,
            Self::Engine(recipe) => recipe.revision,
        }
    }

    pub fn title(&self) -> Text {
        match self {
            Self::Program(recipe) => recipe.title.clone(),
            Self::Engine(recipe) => Text::One(recipe.title.clone()),
        }
    }

    /// What in the recipe says that it is BathynomOS's own.
    pub fn claim_to_be_bathynomos(&self) -> Option<&str> {
        match self {
            Self::Program(recipe) => recipe.claim_to_be_bathynomos(),
            Self::Engine(recipe) => recipe.claim_to_be_bathynomos(),
        }
    }

    /// Whether every id in the recipe is one that only BathynomOS's own have.
    pub fn has_ids_of_bathynomos(&self) -> bool {
        match self {
            Self::Program(recipe) => recipe.has_ids_of_bathynomos(),
            Self::Engine(recipe) => recipe.has_id_of_bathynomos(),
        }
    }
}

/// Reads the recipe in the file at `path`, and checks what the file holds beside it.
pub fn read_recipe(path: &Path) -> Result<AnyRecipe, RecipeFileError> {
    let mut file = RecipeFile::open(path)?;
    if file.is_of_an_engine() {
        // What is right does not depend on where the engine would be.
        let (recipe, _) = file.engine(&PlayerEngineDirs {
            engines: PathBuf::from("/"),
            data: PathBuf::from("/"),
        })?;
        Ok(AnyRecipe::Engine(Box::new(recipe)))
    } else {
        Ok(AnyRecipe::Program(Box::new(file.program()?)))
    }
}

/// The SHA-256 of a recipe file, whose size was checked.
pub(crate) fn digest(path: &Path) -> io::Result<[u8; 32]> {
    let mut whole = Vec::new();
    File::open(path)?.take(FILE_LIMIT).read_to_end(&mut whole)?;
    Ok(Sha256::digest(whole).into())
}

/// The cover in the recipe file at `path`, whose recipe was read before.
pub(crate) fn read_cover(path: &Path) -> Result<Option<Vec<u8>>, RecipeFileError> {
    let mut file = RecipeFile::open(path)?;
    let recipe = file.program()?;
    let cover = recipe.cover.as_ref();
    cover
        .map(|cover| read_entry(&mut file.archive, cover, COVER_LIMIT))
        .transpose()
}

/// Whether a file at `path` in the directory of an engine would be where its manifest is, or
/// pass for it.
fn hides_manifest(path: &str) -> bool {
    let first = path.split('/').next();
    first.is_some_and(|name| name.eq_ignore_ascii_case(ENGINE_MANIFEST))
}

fn useless(name: &str) -> String {
    format!("{name:?} has no use in a recipe")
}

fn read_text(archive: &mut Archive, name: &str, limit: u64) -> Result<String, RecipeFileError> {
    String::from_utf8(read_entry(archive, name, limit)?)
        .map_err(|_| RecipeFileError::Content(format!("{name} is not UTF-8")))
}

fn read_entry(archive: &mut Archive, name: &str, limit: u64) -> Result<Vec<u8>, RecipeFileError> {
    let Some(index) = archive.index_for_name(name) else {
        return refuse(format!("{name} is missing"));
    };
    let entry = archive.by_index(index).map_err(package::from_zip)?;
    if entry.size() > limit {
        return refuse(format!("{name} is over {limit} bytes"));
    }
    let mut bytes = Vec::new();
    entry
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(package::from_io)?;
    Ok(bytes)
}

/// Where a file of the recipe goes over the program, by its name in the archive.
fn layer_file(name: &str) -> Option<LayerPath> {
    let (directory, path) = name.split_once('/')?;
    let layer = [Layer::Program, Layer::Home]
        .into_iter()
        .find(|layer| layer.as_str() == directory)?;
    Some(LayerPath {
        layer,
        path: path.to_owned(),
    })
}
