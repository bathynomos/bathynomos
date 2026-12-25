//! The updates of games and apps that came from a list, Hearth's own or a catalogue
//! ([ADR 0052](../../../../docs/adr/0052-hearths-own-apps.md), "Looking for updates"), or from a
//! store.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hearth_games::GameId;
use hearth_library::RecipeOrigin;

use super::catalogues::offered;
use super::notices::Subject;
use super::update::LOOK_AGAIN_MS;
use super::{Effect, NoticeKind, Shell};

/// What tells of newer versions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum UpdateSource {
    List(RecipeOrigin),
    /// By the id of its program.
    Store(GameId),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct AppUpdates {
    /// The last look at each source, unless the console is to look again.
    looks: HashMap<UpdateSource, Look>,
    /// A source told what it has since the player was last told.
    is_new: bool,
    /// The source whose page showed its updates, since one told what it has.
    seen: Option<UpdateSource>,
    /// The version of each program that the player knows is offered: once is enough.
    told: BTreeMap<GameId, String>,
    /// The programs of the last notice.
    noticed: BTreeSet<GameId>,
}

impl AppUpdates {
    pub(super) fn list_came(&mut self) {
        self.is_new = true;
        self.seen = None;
    }

    pub(super) fn look_again(&mut self) {
        self.looks.clear();
    }

    /// `source` answered, newer or not.
    pub(super) fn answered(&mut self, source: &UpdateSource) {
        if let Some(look) = self.looks.get_mut(source) {
            look.is_answered = true;
        }
    }

    /// A program was put in place: its list may have a newer one since it was asked for.
    pub(super) fn installed(&mut self) {
        self.is_new = true;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    since_ms: u64,
    is_answered: bool,
}

/// A newer version of a program of the console, where it came from.
struct AppUpdate {
    program: GameId,
    title: String,
    version: String,
}

impl Shell {
    /// Whether the console has an older version of the program `id`, which came from `origin`.
    pub(super) fn has_older(&self, id: &GameId, origin: &RecipeOrigin, revision: u64) -> bool {
        let game = self.library.on_console(id);
        let installed = game.and_then(|game| game.program.as_ref());
        installed.is_some_and(|program| program.origin == *origin && program.revision < revision)
    }

    /// When the console asks a source by itself; none while it asks none, as during play.
    pub(super) fn app_updates_deadline_ms(&self) -> Option<u64> {
        let dues = self.sources_in_use().into_iter();
        dues.map(|(_, due_ms)| due_ms).min()
    }

    /// The sources that the console asks by itself, with when each is due: the list of Hearth's
    /// own apps, and the catalogues and stores that something on the console came from.
    fn sources_in_use(&self) -> Vec<(UpdateSource, u64)> {
        if !self.preferences.look_for_updates || !self.connected() || !self.at_home() {
            return Vec::new();
        }
        let is_used = |origin: &RecipeOrigin| {
            let mut programs = self.library.programs();
            programs.any(|program| program.origin == *origin)
        };
        let catalogues = self.catalogues().iter();
        let catalogues = catalogues
            .map(|catalogue| RecipeOrigin::Catalogue(catalogue.address.clone()))
            .filter(is_used);
        let hearths = (self.import.has_hearth_apps()).then_some(RecipeOrigin::HearthApps);
        let looks = &self.app_updates.looks;
        let lists = hearths
            .into_iter()
            .chain(catalogues)
            .map(UpdateSource::List);
        lists
            .chain(self.stores_in_use().into_iter().map(UpdateSource::Store))
            .map(|source| {
                let look = looks.get(&source);
                let due_ms = look.map_or(0, |look| look.since_ms + LOOK_AGAIN_MS);
                (source, due_ms)
            })
            .collect()
    }

    /// Asks the sources that are due. Those that did not answer before the connection was
    /// lost are due once it is back.
    pub(super) fn look_for_app_updates(&mut self) -> Vec<Effect> {
        if !self.connected() {
            self.app_updates.looks.retain(|_, look| look.is_answered);
        }
        let mut effects = Vec::new();
        for (source, due_ms) in self.sources_in_use() {
            if self.now_ms < due_ms {
                continue;
            }
            let look = Look {
                since_ms: self.now_ms,
                is_answered: false,
            };
            self.app_updates.looks.insert(source.clone(), look);
            match source {
                UpdateSource::List(RecipeOrigin::HearthApps) => {
                    effects.push(self.look_for_hearth_apps());
                }
                UpdateSource::List(RecipeOrigin::Catalogue(address)) => {
                    effects.extend(self.renew_catalogue(address));
                }
                UpdateSource::List(RecipeOrigin::Drive) => {}
                UpdateSource::Store(store) => effects.extend(self.ask_for_games(&store)),
            }
        }
        effects
    }

    /// Tells once of each version that a source has, unless the page of that source shows it.
    /// The notice waits for home and for the picture, as that of the system does.
    pub(super) fn tell_app_updates(&mut self) {
        if self.screen.shows_the_game() || self.current_launch().is_some() {
            self.notices.remove(Subject::AppUpdates);
        }
        if !self.app_updates.is_new {
            return;
        }
        if let Some(source) = self.shown_source()
            && self.app_updates.seen.as_ref() != Some(&source)
        {
            for update in self.updates_from(&source) {
                let told = &mut self.app_updates.told;
                told.insert(update.program, update.version);
            }
            self.app_updates.seen = Some(source);
        }
        if !self.preferences.look_for_updates || !self.at_home() || self.idle.is_idle() {
            return;
        }
        self.app_updates.is_new = false;
        let catalogues = self.catalogues().iter();
        let lists = catalogues
            .map(|catalogue| RecipeOrigin::Catalogue(catalogue.address.clone()))
            .chain([RecipeOrigin::HearthApps])
            .map(UpdateSource::List);
        let stores = self.stores_in_use().into_iter().map(UpdateSource::Store);
        let mut updates: Vec<_> = lists
            .chain(stores)
            .flat_map(|source| self.updates_from(&source))
            .collect();
        for entry in self.transfers.entries() {
            updates.retain(|update| entry.program != Some(update.program));
        }
        // The sources answer apart: the notice still there tells of all that they bring.
        let is_there = self.notices.has(Subject::AppUpdates);
        let AppUpdates { told, noticed, .. } = &mut self.app_updates;
        let is_told = |update: &AppUpdate| told.get(&update.program) == Some(&update.version);
        if updates.iter().all(is_told) {
            return;
        }
        updates.retain(|update| !is_told(update) || is_there && noticed.contains(&update.program));
        *noticed = updates.iter().map(|update| update.program).collect();
        told.extend(
            updates
                .iter()
                .map(|update| (update.program, update.version.clone())),
        );
        let kind = match updates.as_slice() {
            [update] => NoticeKind::AppUpdate(update.title.clone()),
            _ => NoticeKind::AppUpdates(updates.len()),
        };
        self.notify(kind, Subject::AppUpdates);
    }

    /// The source whose page shows.
    fn shown_source(&self) -> Option<UpdateSource> {
        if self.import_open() && self.import.shows_hearth_apps() {
            return Some(UpdateSource::List(RecipeOrigin::HearthApps));
        }
        if self.store_is_shown() {
            return self.store().map(|store| UpdateSource::Store(store.id));
        }
        let catalogue = self.catalogue()?;
        Some(UpdateSource::List(RecipeOrigin::Catalogue(
            catalogue.address.clone(),
        )))
    }

    fn updates_from(&self, source: &UpdateSource) -> Vec<AppUpdate> {
        let origin = match source {
            UpdateSource::List(origin) => origin,
            UpdateSource::Store(store) => {
                let newer = self.newer_in_store(store).into_iter();
                return newer
                    .filter_map(|offer| {
                        Some(AppUpdate {
                            program: offer.id,
                            title: offer.game.title.clone(),
                            version: offer.game.version.clone()?,
                        })
                    })
                    .collect();
            }
        };
        let offers: Vec<(&str, u64)> = match origin {
            RecipeOrigin::HearthApps => (self.import.hearth_apps())
                .iter()
                .map(|app| (app.recipe.id.as_str(), app.recipe.revision))
                .collect(),
            RecipeOrigin::Catalogue(address) => {
                let mut catalogues = self.catalogues().iter();
                let catalogue = catalogues.find(|one| one.address == *address);
                (catalogue.map_or(&[][..], offered).iter())
                    .map(|program| (program.id.as_str(), program.revision))
                    .collect()
            }
            RecipeOrigin::Drive => Vec::new(),
        };
        offers
            .into_iter()
            .map(|(id, revision)| (GameId::of_recipe(id), revision))
            .filter(|(id, revision)| self.has_older(id, origin, *revision))
            .filter_map(|(program, revision)| {
                let game = self.library.on_console(&program)?;
                Some(AppUpdate {
                    program,
                    title: game.title.clone(),
                    version: revision.to_string(),
                })
            })
            .collect()
    }
}
