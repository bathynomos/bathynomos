//! Reading `index.toml`, the list of the recipes that one place publishes.

use std::num::NonZeroU64;

use serde::Deserialize;

use crate::parse::{
    RecipeError, Result, digest, engine_id, id, invalid, line, need, numbered, path, table, text,
    unique,
};
use crate::{
    EngineRecipe, Kind, Processor, Recipe, Text, is_id_of_bathynomos, is_named_bathynomos,
};

/// The name of an index in the directory it describes.
pub const INDEX: &str = "index.toml";

/// The format this version reads.
const FORMAT: i64 = 1;

/// Largest index, in bytes.
pub const INDEX_LIMIT: u64 = 1024 * 1024;

/// Recipes that one place publishes, as its `index.toml` describes them.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Index {
    /// Of who publishes it, as the player reads it.
    pub name: String,
    /// Grows with each version of the list of BathynomOS's own apps, which alone has one.
    pub number: Option<u64>,
    pub recipes: Vec<Listed>,
    /// Those of engines, which a console shows in developer mode only.
    pub engines: Vec<ListedEngine>,
}

/// The type of the recipe of an engine, for a [`Listed`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct EngineKind;

/// A recipe in an [`Index`].
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Listed<K = Kind> {
    pub id: String,
    pub title: Text,
    pub kind: K,
    pub revision: u64,
    /// Those that its programs are for, but for any that this BathynomOS does not know.
    pub processors: Vec<Processor>,
    /// The path of its file from the directory of the index.
    pub file: String,
    /// Of its file, in bytes.
    pub size: u64,
    pub sha256: [u8; 32],
}

/// The recipe of an engine in an [`Index`].
pub type ListedEngine = Listed<EngineKind>;

impl Listed {
    /// Whether `recipe` is what the index says of its file.
    pub fn describes(&self, recipe: &Recipe) -> bool {
        (&self.id, self.kind, self.revision) == (&recipe.id, recipe.kind, recipe.revision)
            && self.processors == recipe.processors
    }
}

impl ListedEngine {
    /// Whether `recipe` is what the index says of its file.
    pub fn describes(&self, recipe: &EngineRecipe) -> bool {
        (&self.id, self.revision) == (&recipe.id, recipe.revision)
            && self.processors == recipe.processors
    }
}

impl<K> Listed<K> {
    fn with_kind<L>(self, kind: L) -> Listed<L> {
        Listed {
            id: self.id,
            title: self.title,
            kind,
            revision: self.revision,
            processors: self.processors,
            file: self.file,
            size: self.size,
            sha256: self.sha256,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIndex {
    name: String,
    number: Option<NonZeroU64>,
    #[serde(default)]
    recipe: Vec<RawListed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawListed {
    id: String,
    title: Text,
    #[serde(rename = "type")]
    kind: RawListedKind,
    revision: NonZeroU64,
    processors: Vec<String>,
    file: String,
    size: NonZeroU64,
    sha256: String,
}

/// What a place may publish.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum RawListedKind {
    Game,
    App,
    Engine,
    /// One that this BathynomOS does not know: the rest of the index still holds.
    #[serde(other)]
    Unknown,
}

impl Index {
    /// The index without the recipes whose programs are not for `processor`.
    pub fn on(mut self, processor: Processor) -> Self {
        self.recipes
            .retain(|listed| listed.processors.contains(&processor));
        self.engines
            .retain(|listed| listed.processors.contains(&processor));
        self
    }

    /// Reads the text of an `index.toml`, but for the recipes of a type that this BathynomOS does
    /// not know. One with a number holds BathynomOS's own apps and nothing else, and one without
    /// bears no name of BathynomOS's
    /// ([ADR 0052](../../../docs/adr/0052-bathynomos-own-apps.md)). Whether BathynomOS published it
    /// is for its signature to tell.
    pub fn parse(text: &str) -> Result<Self> {
        need(text.len() as u64 <= INDEX_LIMIT, || {
            format!("{INDEX} is over {INDEX_LIMIT} bytes")
        })?;
        let table = table(INDEX, FORMAT, text)?;
        let raw = RawIndex::deserialize(table)
            .map_err(|error| RecipeError::Syntax(INDEX, error.to_string()))?;
        unique(
            raw.recipe.iter().map(|recipe| &recipe.id),
            "two recipes have the id",
        )?;
        raw.check_owner()?;
        let mut index = Self {
            name: line("name", raw.name)?,
            number: raw.number.map(NonZeroU64::get),
            recipes: Vec::new(),
            engines: Vec::new(),
        };
        for listed in numbered("recipe", raw.recipe, RawListed::check)? {
            match listed.kind {
                RawListedKind::Game => index.recipes.push(listed.with_kind(Kind::Game)),
                RawListedKind::App => index.recipes.push(listed.with_kind(Kind::App)),
                RawListedKind::Engine => index.engines.push(listed.with_kind(EngineKind)),
                RawListedKind::Unknown => {}
            }
        }
        Ok(index)
    }
}

impl RawIndex {
    fn check_owner(&self) -> Result<()> {
        let is_bathynomos = self.number.is_some();
        if !is_bathynomos && is_named_bathynomos(&self.name) {
            return Err(RecipeError::NotBathynomos(format!(
                "only BathynomOS's own list may bear its name: {:?}",
                self.name
            )));
        }
        for recipe in &self.recipe {
            if is_id_of_bathynomos(&recipe.id) != is_bathynomos {
                return Err(RecipeError::NotBathynomos(format!(
                    "ids that start with bathynomos- are those of the numbered list, and of no \
                     other: {:?}",
                    recipe.id
                )));
            }
            let is_app = !matches!(recipe.kind, RawListedKind::Game | RawListedKind::Engine);
            need(!is_bathynomos || is_app, || {
                format!("the numbered list is for apps: {:?}", recipe.id)
            })?;
        }
        Ok(())
    }
}

impl RawListed {
    fn check(self, at: &str) -> Result<Listed<RawListedKind>> {
        let id = match self.kind {
            RawListedKind::Engine => engine_id(&format!("{at}, id"), self.id)?,
            _ => id(&format!("{at}, id"), self.id)?,
        };
        let title = text(&format!("{at}, title"), self.title)?;
        need(!self.processors.is_empty(), || {
            format!("{at} has no processor")
        })?;
        unique(&self.processors, &format!("{at}, processors has twice"))?;
        let file = path(&format!("{at}, file"), self.file)?;
        let sha256 = digest(&self.sha256)
            .ok_or_else(|| invalid(format!("{at}, sha256 is not 64 hexadecimal digits")))?;
        Ok(Listed {
            id,
            title,
            kind: self.kind,
            revision: self.revision.get(),
            processors: self
                .processors
                .iter()
                // One that this BathynomOS does not know leaves the rest of the index whole.
                .filter_map(|name| Processor::named(name))
                .collect(),
            file,
            size: self.size.get(),
            sha256,
        })
    }
}
