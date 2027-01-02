//! What a console installs beside a game, and that says itself which game it is for: updates
//! and add-ons
//! ([ADR 0055](../../../docs/adr/0055-updates-and-add-ons-of-imported-games.md#titles-that-say-which-game-they-are-for)).
//!
//! The reader of a system's titles gives the number that a game and what goes with it share.
//! What follows from it is the same for every system.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use bathynomos_id::SystemId;
use serde::{Deserialize, Serialize};

use crate::n3ds;
use crate::own_names::OwnNames;
use crate::package::PackageError;

/// What a game and the titles that go with it share, unique among the games of a system.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GameNumber(pub u64);

/// What a title brings to its game.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Takes the place of an earlier update.
    Update,
    /// Is there beside the others.
    AddOn,
}

/// An update or an add-on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Title {
    pub kind: Kind,
    /// The game that it is for.
    pub game: GameNumber,
    /// The name of its file beside the game, the same for each version of it.
    pub file: String,
    pub version: u16,
    /// The same as its console shows it.
    pub shown_version: String,
    /// Those that its file has, which may not be all that it ever had.
    pub contents: BTreeSet<u16>,
    /// As its maker named it.
    pub name: Option<String>,
}

/// What a file says of itself, which needs none of the keys of its console.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Label {
    /// The game that it is, or is for.
    pub game: GameNumber,
    /// What it brings to that game, when it is not the game itself.
    pub beside: Option<Beside>,
    pub names: OwnNames,
}

/// An update or an add-on, as its label tells it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Beside {
    pub kind: Kind,
    pub version: u16,
    /// The same as its console shows it.
    pub shown_version: String,
}

/// What a file of a drive is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Holds {
    /// A game, with its number if its system gives it one that BathynomOS reads.
    Game(Option<GameNumber>),
    /// The same, in this part of the file.
    GameIn(Option<GameNumber>, Range<u64>),
    /// What goes with a game.
    Title(Title),
}

impl Default for Holds {
    fn default() -> Self {
        Self::Game(None)
    }
}

impl Holds {
    /// The number of the game that it is.
    pub fn game(&self) -> Option<GameNumber> {
        match self {
            Self::Game(number) | Self::GameIn(number, _) => *number,
            Self::Title(_) => None,
        }
    }

    pub fn title(&self) -> Option<&Title> {
        match self {
            Self::Title(title) => Some(title),
            Self::Game(_) | Self::GameIn(..) => None,
        }
    }
}

/// What a title does to a game that has a version of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    /// Takes its place.
    Replaces,
    /// Nothing: the game has it whole.
    Same,
    /// It is older.
    Older,
    /// Its place would cost the game contents that it lacks.
    LosesContents,
}

/// Whether updates and add-ons for games of `system` say which game they are for.
pub fn has_titles(system: SystemId) -> bool {
    system == SystemId::N3ds
}

/// The number of the game of `system` in the file at `path`, if it has one.
pub fn number_of(system: SystemId, path: &Path) -> Result<Option<GameNumber>, PackageError> {
    match system {
        SystemId::N3ds => n3ds::number_of(path),
        _ => Ok(None),
    }
}

/// The title, whole and readable, in the file at `path`, for a game of `system`.
pub fn read(system: SystemId, path: &Path) -> Result<Title, PackageError> {
    match system {
        SystemId::N3ds => n3ds::whole_title(path),
        _ => Err(PackageError::NotRecognised),
    }
}

/// What the file at `path` says of itself, with its system. `None` when it is for no system whose
/// games have a number.
pub fn label(path: &Path) -> Result<Option<(SystemId, Label)>, PackageError> {
    Ok(n3ds::label(path)?.map(|label| (SystemId::N3ds, label)))
}

impl Title {
    /// What it does to a game that has `present`, the same title.
    pub fn over(&self, present: &Self) -> Effect {
        if self.version < present.version {
            return Effect::Older;
        }
        if self.version == present.version && self.contents.is_subset(&present.contents) {
            return Effect::Same;
        }
        if self.kind == Kind::AddOn && !self.contents.is_superset(&present.contents) {
            return Effect::LosesContents;
        }
        Effect::Replaces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(kind: Kind, version: u16, contents: &[u16]) -> Title {
        Title {
            kind,
            game: GameNumber(1),
            file: "title".into(),
            version,
            shown_version: String::new(),
            contents: contents.iter().copied().collect(),
            name: None,
        }
    }

    #[test]
    fn a_title_replaces_an_older_one_only() {
        let update = |version| title(Kind::Update, version, &[0, 1]);
        assert_eq!(update(2).over(&update(1)), Effect::Replaces);
        assert_eq!(update(1).over(&update(1)), Effect::Same);
        assert_eq!(update(1).over(&update(2)), Effect::Older);
        let without_manual = title(Kind::Update, 3, &[0]);
        assert_eq!(without_manual.over(&update(2)), Effect::Replaces);
    }

    #[test]
    fn an_add_on_never_takes_contents_away() {
        let add_on = |version, contents: &[u16]| title(Kind::AddOn, version, contents);
        let present = add_on(1, &[0, 1]);
        assert_eq!(add_on(1, &[0]).over(&present), Effect::Same);
        assert_eq!(add_on(1, &[0, 1, 2]).over(&present), Effect::Replaces);
        assert_eq!(add_on(1, &[0, 2]).over(&present), Effect::LosesContents);
        assert_eq!(add_on(2, &[0]).over(&present), Effect::LosesContents);
    }
}
