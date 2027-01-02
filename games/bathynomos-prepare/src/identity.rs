//! What a file is, as the game in it or the lists of titles tell: who made the file chose its
//! name.

use std::io;
use std::path::Path;

use bathynomos_game_files::catalog::Catalog;
use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::own_names::OwnNames;
use bathynomos_game_files::package::PackageError;
use bathynomos_game_files::scan::{FoundGame, Source};
use bathynomos_game_files::titles::{self, Beside, GameNumber, Label};
use bathynomos_game_files::{nds, nintendo_code};
use bathynomos_id::SystemId;
use tracing::debug;

use crate::copy::{copy, read};
use crate::pack::{PackError, parts};

/// What is known of a file without its name.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Identity {
    pub system: Option<SystemId>,
    /// In the language of the player, if the game has it.
    pub title: Option<String>,
    /// As the game is known abroad.
    pub english: Option<String>,
    /// The game that it is, or is for.
    pub game: Option<GameNumber>,
    /// What it brings to that game, when it is not the game itself.
    pub beside: Option<Beside>,
}

/// Tells what files are.
pub struct Identifier {
    catalog: Catalog,
    language: String,
}

impl Identifier {
    /// `catalog` is the folder of the lists of titles, which may lack some or all of them, and
    /// `language` that of the player, such as `fr` or `pt-BR`.
    pub fn new(catalog: &Path, language: &str) -> Self {
        Self {
            catalog: Catalog::new(catalog),
            language: language.to_owned(),
        }
    }

    /// What a game is. Reads it whole when only its digest tells.
    pub fn game(&mut self, game: &FoundGame, interrupt: &Interrupt) -> Identity {
        let system = game.system();
        let known = match (&game.source, system) {
            // Its maker named it.
            (Source::Package { .. }, _) => Ok(Identity::default()),
            (Source::File { path }, SystemId::N3ds | SystemId::Gc | SystemId::Wii) => {
                self.of_file(path)
            }
            (Source::File { path }, SystemId::Nds) => {
                nds::own_names(path).map(|names| self.named(&names))
            }
            _ => Ok(Identity::default()),
        };
        let mut known = known.unwrap_or_else(|error| {
            debug!(path = %game.path().display(), %error, "nothing tells what a game is");
            Identity::default()
        });
        if known.title.is_none() && !matches!(game.source, Source::Package { .. }) {
            known.title = self.of_digest(game, interrupt);
            known.english.clone_from(&known.title);
        }
        // That of an archive is known by what the search read at its start.
        if let Some(title) = game.holds.title() {
            known.game = Some(title.game);
            known.beside = Some(Beside {
                kind: title.kind,
                version: title.version,
                shown_version: title.shown_version.clone(),
            });
        }
        known.game = known.game.or(game.holds.game());
        known.system = Some(system);
        known
    }

    /// What a file is that no game was found in, because it is encrypted for example.
    pub fn file(&mut self, path: &Path) -> Identity {
        self.of_file(path).unwrap_or_else(|error| {
            debug!(path = %path.display(), %error, "nothing tells what a file is");
            Identity::default()
        })
    }

    fn of_file(&mut self, path: &Path) -> Result<Identity, PackageError> {
        if let Some((system, label)) = titles::label(path)? {
            let Label {
                game,
                beside,
                names,
            } = label;
            return Ok(Identity {
                system: Some(system),
                game: Some(game),
                beside,
                ..self.named(&names)
            });
        }
        let Some((system, code)) = nintendo_code(path)? else {
            return Ok(Identity::default());
        };
        let title = self.catalog.title_of_code(system, code);
        Ok(Identity {
            system: Some(system),
            english: title.clone(),
            title,
            ..Identity::default()
        })
    }

    fn named(&self, names: &OwnNames) -> Identity {
        let spoken = |language: &str| names.spoken(language).map(str::to_owned);
        Identity {
            title: spoken(&self.language),
            english: spoken("en"),
            ..Identity::default()
        }
    }

    /// The title that the lists have for a cartridge.
    fn of_digest(&mut self, game: &FoundGame, interrupt: &Interrupt) -> Option<String> {
        let system = game.system();
        if !self.catalog.has(system) || matches!(system, SystemId::Gc | SystemId::Wii) {
            return None;
        }
        let digest = || -> Result<_, PackError> {
            let parts = parts(game)?;
            let file = parts.iter().find(|file| file.data);
            let file = file.ok_or(PackError::Changed)?;
            let mut archive = game.open_archive()?;
            read(file, None, archive.as_mut(), |source| {
                copy(
                    source,
                    &mut io::sink(),
                    file.found.size,
                    interrupt,
                    &mut |_| {},
                )
            })
        };
        match digest() {
            Ok(digests) => self.catalog.title(system, &digests.sha1),
            Err(error) => {
                debug!(path = %game.path().display(), %error, "a game has no digest");
                None
            }
        }
    }
}
