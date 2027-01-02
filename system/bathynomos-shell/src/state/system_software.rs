//! The system software of the consoles whose games need it, which the player brings
//! (`docs/design/content.md`, "Games that need system software").

use bathynomos_games::SystemId;
use bathynomos_library::InstalledSoftware;

use super::options::Options;
use super::{Confirm, Effect, Screen, Shell};
use crate::storage::Command;

impl Shell {
    /// The system software that the console has.
    pub fn system_software(&self) -> &[InstalledSoftware] {
        self.system_software.as_deref().unwrap_or_default()
    }

    /// What it takes, in bytes.
    pub fn system_software_size(&self) -> u64 {
        let sizes = self.system_software().iter().map(|software| software.size);
        sizes.sum()
    }

    /// Whether `game` needs system software that the console lacks, as far as is known.
    pub fn lacks_system_software(&self, game: usize) -> bool {
        let Some(installed) = &self.system_software else {
            return false;
        };
        let has = |system: SystemId| installed.iter().any(|software| software.system == system);
        self.library.get(game).is_some_and(|game| {
            self.library.needs_system_software(game.system) && !has(game.system)
        })
    }

    /// A on the tile of a game: the page of one that lacks its system software says so.
    pub(super) fn activate_tile(&mut self, game: usize) -> Vec<Effect> {
        let is_open = self.open_game() == Some(game);
        if self.recovering || is_open || !self.runs(game) || !self.lacks_system_software(game) {
            return self.activate(game);
        }
        let options = Options::new(game, &self.game_conditions(game));
        self.screen = Screen::home(Some(options));
        self.read_additions(game)
    }

    pub(super) fn system_software_read(&mut self, installed: Vec<InstalledSoftware>) {
        if installed.is_empty() && self.settings_dialog() == Some(Confirm::RemoveSystemSoftware) {
            self.show_settings_dialog(None);
        }
        self.system_software = Some(installed);
    }

    /// The player confirmed that it leaves the console.
    pub(super) fn remove_system_software(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        self.transfers.storage_freed();
        let mut effects = vec![Effect::Storage(Command::RemoveSystemSoftware)];
        effects.extend(self.measure_storage());
        // What they hold is not on the console any more.
        effects.extend(self.scan_drives_unless_copying());
        effects
    }
}
