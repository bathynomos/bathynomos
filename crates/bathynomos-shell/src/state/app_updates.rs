//! The updates of games and apps that came from a list: BathynomOS's own, or a catalogue
//! ([ADR 0052](../../../../docs/adr/0052-bathynomos-own-apps.md), "Looking for updates").

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bathynomos_games::GameId;
use bathynomos_library::{Catalogue, RecipeOrigin};

use super::catalogues::offered;
use super::notices::Subject;
use super::update::LOOK_AGAIN_MS;
use super::{Effect, NoticeKind, Shell};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct AppUpdates {
    /// The last look at each list, unless the console is to look again.
    looks: HashMap<RecipeOrigin, Look>,
    /// A list or a transfer changed since the player was last told.
    is_new: bool,
    /// The transfers are known: the player asked for what they install.
    knows_transfers: bool,
    /// The list whose page showed its updates, since something changed.
    seen: Option<RecipeOrigin>,
    /// The revision of each program that the player knows is offered: once is enough.
    told: BTreeMap<GameId, u64>,
    /// The programs of the last notice.
    noticed: BTreeSet<GameId>,
}

impl AppUpdates {
    /// A list came, or a transfer ended or was removed: there may be something to tell.
    pub(super) fn changed(&mut self) {
        self.is_new = true;
        self.seen = None;
    }

    pub(super) fn transfers_known(&mut self) {
        self.knows_transfers = true;
        self.changed();
    }

    /// The player asked for this version.
    pub(super) fn asked(&mut self, program: GameId, revision: u64) {
        self.told.insert(program, revision);
    }

    pub(super) fn look_again(&mut self) {
        self.looks.clear();
    }

    /// The server of the list `origin` answered, newer or not.
    pub(super) fn answered(&mut self, origin: &RecipeOrigin) {
        if let Some(look) = self.looks.get_mut(origin) {
            look.is_answered = true;
        }
    }

    /// The lists that did not answer are asked again. Their servers may have refused a clock
    /// that was wrong, or have been out of reach of the network before.
    pub(super) fn ask_the_silent_again(&mut self) {
        self.looks.retain(|_, look| look.is_answered);
    }

    /// The catalogues are now `all`. One added again is read again.
    pub(super) fn catalogues_are(&mut self, all: &[Catalogue]) {
        self.looks.retain(|origin, _| match origin {
            RecipeOrigin::Catalogue(address) => all.iter().any(|one| one.address == *address),
            RecipeOrigin::BathynomosApps | RecipeOrigin::Drive => true,
        });
        self.changed();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    since_ms: u64,
    is_answered: bool,
}

/// A newer version of a program of the console, in the list that it came from.
struct AppUpdate {
    program: GameId,
    title: String,
    revision: u64,
}

impl Shell {
    /// Whether the console has an older version of the program `id`, which came from `origin`.
    pub(super) fn has_older(&self, id: &GameId, origin: &RecipeOrigin, revision: u64) -> bool {
        let game = self.library.position(id);
        let installed = game.and_then(|game| self.library.get(game)?.program.as_ref());
        installed.is_some_and(|program| program.origin == *origin && program.revision < revision)
    }

    /// When the console reads a list by itself; none while it reads none, as during play.
    pub(super) fn app_updates_deadline_ms(&self) -> Option<u64> {
        let dues = self.lists_in_use().into_iter();
        dues.map(|(_, due_ms)| due_ms).min()
    }

    /// The lists that the console reads by itself, with when each is due: that of BathynomOS's own
    /// apps, and the catalogues that something on the console came from.
    fn lists_in_use(&self) -> Vec<(RecipeOrigin, u64)> {
        if !self.preferences.look_for_updates || !self.connected() || !self.at_home() {
            return Vec::new();
        }
        let is_used = |origin: &RecipeOrigin| {
            let mut games = (0..self.library.len()).filter_map(|game| self.library.get(game));
            games.any(|game| (game.program.as_ref()).is_some_and(|one| one.origin == *origin))
        };
        let catalogues = self.catalogues().iter();
        let catalogues = catalogues
            .map(|catalogue| RecipeOrigin::Catalogue(catalogue.address.clone()))
            .filter(is_used);
        let of_bathynomos =
            (self.import.has_bathynomos_apps()).then_some(RecipeOrigin::BathynomosApps);
        let looks = &self.app_updates.looks;
        of_bathynomos
            .into_iter()
            .chain(catalogues)
            .map(|origin| {
                let look = looks.get(&origin);
                let due_ms = look.map_or(0, |look| look.since_ms + LOOK_AGAIN_MS);
                (origin, due_ms)
            })
            .collect()
    }

    /// Asks for the lists that are due. Those that did not answer before the connection was
    /// lost are due once it is back.
    pub(super) fn look_for_app_updates(&mut self) -> Vec<Effect> {
        if !self.connected() {
            self.app_updates.ask_the_silent_again();
        }
        let mut effects = Vec::new();
        for (origin, due_ms) in self.lists_in_use() {
            if self.now_ms < due_ms {
                continue;
            }
            let look = Look {
                since_ms: self.now_ms,
                is_answered: false,
            };
            self.app_updates.looks.insert(origin.clone(), look);
            match origin {
                RecipeOrigin::BathynomosApps => effects.push(self.look_for_bathynomos_apps()),
                RecipeOrigin::Catalogue(address) => effects.extend(self.renew_catalogue(address)),
                RecipeOrigin::Drive => {}
            }
        }
        effects
    }

    /// Tells once of each version that a list brought, unless the page of that list shows it.
    /// The notice waits for home and for the picture, as that of the system does.
    pub(super) fn tell_app_updates(&mut self) {
        if self.screen.shows_the_game() || self.current_launch().is_some() {
            self.notices.remove(Subject::AppUpdates);
        }
        if !self.app_updates.is_new || !self.app_updates.knows_transfers {
            return;
        }
        if let Some(origin) = self.shown_list()
            && self.app_updates.seen.as_ref() != Some(&origin)
        {
            for update in self.updates_from(&origin) {
                let told = &mut self.app_updates.told;
                told.insert(update.program, update.revision);
            }
            self.app_updates.seen = Some(origin);
        }
        if !self.preferences.look_for_updates || !self.at_home() || self.idle.is_idle() {
            return;
        }
        self.app_updates.is_new = false;
        let catalogues = self.catalogues().iter();
        let origins: Vec<_> = catalogues
            .map(|catalogue| RecipeOrigin::Catalogue(catalogue.address.clone()))
            .chain([RecipeOrigin::BathynomosApps])
            .collect();
        let mut updates: Vec<_> = origins
            .iter()
            .flat_map(|origin| self.updates_from(origin))
            .collect();
        for entry in self.transfers.entries() {
            updates.retain(|update| entry.program != Some(update.program));
        }
        // The lists answer apart: the notice still there tells of all that they bring.
        let is_there = self.notices.has(Subject::AppUpdates);
        let AppUpdates { told, noticed, .. } = &mut self.app_updates;
        let is_told = |update: &AppUpdate| told.get(&update.program) == Some(&update.revision);
        if updates.iter().all(is_told) {
            return;
        }
        updates.retain(|update| !is_told(update) || is_there && noticed.contains(&update.program));
        *noticed = updates.iter().map(|update| update.program).collect();
        told.extend(
            updates
                .iter()
                .map(|update| (update.program, update.revision)),
        );
        let kind = match updates.as_slice() {
            [update] => NoticeKind::AppUpdate(update.title.clone()),
            _ => NoticeKind::AppUpdates(updates.len()),
        };
        self.notify(kind, Subject::AppUpdates);
    }

    /// The list whose page shows.
    fn shown_list(&self) -> Option<RecipeOrigin> {
        if self.import_open() && self.import.shows_bathynomos_apps() {
            return Some(RecipeOrigin::BathynomosApps);
        }
        let catalogue = self.catalogue()?;
        Some(RecipeOrigin::Catalogue(catalogue.address.clone()))
    }

    fn updates_from(&self, origin: &RecipeOrigin) -> Vec<AppUpdate> {
        let offers: Vec<(&str, u64)> = match origin {
            RecipeOrigin::BathynomosApps => (self.import.bathynomos_apps())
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
                let game = self.library.get(self.library.position(&program)?)?;
                Some(AppUpdate {
                    program,
                    title: game.title.clone(),
                    revision,
                })
            })
            .collect()
    }
}
