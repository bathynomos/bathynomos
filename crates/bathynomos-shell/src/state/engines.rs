//! What follows a change of the engines in use, those that the player brings: which
//! games the console lists and takes.

use super::settings::Place;
use super::{Confirm, Dialog, DriveFocus, Effect, MenuOver, Options, Screen, Shell, Slot};

impl Shell {
    /// Applies the change of the engines that is due, unless it unlists the open game,
    /// whose end it then waits for.
    pub(super) fn follow_engines(&mut self) -> Vec<Effect> {
        let open = self.session_game().and_then(|game| self.library.get(game));
        let Some(systems) = self
            .systems_due
            .take_if(|systems| open.is_none_or(|open| systems.run(open)))
        else {
            return Vec::new();
        };
        let in_row = self.recent().slot(self.home.recent_focus);
        let in_tab = self.focused_in_library();
        let in_list = self.listed_if_open();
        let in_settings = match self.settings_screen.place() {
            Place::StorageGames(game)
            | Place::GamesDrive {
                focus: DriveFocus::Game(game),
                ..
            } => self.listed_game(game).map(|row| (game, row)),
            _ => None,
        };
        let changed = self.library.set_systems(systems);
        self.close_unlisted();
        self.follow_list(&in_list);
        self.settle_home(in_row, in_tab);
        if let Some((game, row)) = in_settings
            && self.library.row(game).is_none()
        {
            self.dismiss_dialog();
            self.listed_game_removed(row);
        }
        if !changed {
            return Vec::new();
        }
        let mut effects = vec![Effect::TakeGames];
        effects.extend(self.scan_drives_unless_copying());
        effects.extend(self.measure_storage());
        effects
    }

    /// The layers over home, under quick access or not, that are about a game no
    /// longer listed close.
    fn close_unlisted(&mut self) {
        let library = &self.library;
        let unlisted = |game| library.row(game).is_none();
        let (Screen::Home { options, dialog }
        | Screen::QuickAccess {
            over: MenuOver::Home { options, dialog },
            ..
        }) = &mut self.screen
        else {
            return;
        };
        options.take_if(|&mut Options { game, .. }| unlisted(game));
        dialog.take_if(|Dialog { confirm, .. }| match *confirm {
            Confirm::Switch { to: game } | Confirm::RemoveGame { game } => unlisted(game),
            _ => false,
        });
    }

    /// Once games came or went, keeps the focus of the recent row on `in_row` and that of
    /// the library on `in_tab`, or on a game beside the one that went.
    pub(super) fn settle_home(&mut self, in_row: Option<Slot>, in_tab: Option<usize>) {
        self.forget_gone_platform();
        self.follow_in_tab(in_tab);
        self.follow_in_row(in_row);
        let row = self.recent();
        if let Some(Slot::Game(game)) = in_row
            && !row.library_tile()
            && !row.filled().contains(&Slot::Game(game))
        {
            let last = row.filled().len().saturating_sub(1);
            self.home.recent_focus = self.home.recent_focus.min(last);
        }
        self.home.leave_small_library(&row);
    }
}
