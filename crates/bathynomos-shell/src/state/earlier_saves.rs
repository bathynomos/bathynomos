//! The earlier saves of the game whose page is open (`docs/design/content.md`, "Earlier
//! saves").

use bathynomos_games::{GameId, ProfileId};

use super::add::vertical;
use super::options::{GamePage, Options};
use super::{Act, Confirm, Effect, MenuOver, NoticeKind, Screen, Shell, Subject};
use crate::home_devices::{Command, EarlierSave};

#[derive(Debug, Clone, Default)]
pub(super) struct EarlierSaves {
    /// Whose they are, once they were asked for.
    of: Option<(ProfileId, GameId)>,
    /// The last one replaced first.
    saves: Vec<EarlierSave>,
}

impl Shell {
    /// Those of the current player, the last one replaced first; empty until they are known.
    pub fn earlier_saves(&self, game: usize) -> &[EarlierSave] {
        let is_of = |(player, of): (ProfileId, GameId)| {
            Some(player) == self.profiles.current()
                && self.library.get(game).is_some_and(|game| game.id == of)
        };
        if self.earlier_saves.of.is_some_and(is_of) {
            &self.earlier_saves.saves
        } else {
            &[]
        }
    }

    /// Asks for those of the game whose page opened, or of the player that took the place of
    /// another, and for none once it closed.
    pub(super) fn follow_earlier_saves(&mut self) -> Vec<Effect> {
        let game = self
            .options()
            .filter(|_| self.my_devices.is_known())
            .and_then(|options| self.library.get(options.game))
            .map(|game| game.id);
        let of = self.profiles.current().zip(game);
        if of == self.earlier_saves.of {
            return Vec::new();
        }
        self.earlier_saves = EarlierSaves {
            of,
            saves: Vec::new(),
        };
        vec![Effect::HomeDevices(Command::FollowEarlierSaves(of))]
    }

    pub(super) fn earlier_saves_reported(
        &mut self,
        player: ProfileId,
        game: GameId,
        saves: Vec<EarlierSave>,
    ) {
        if self.earlier_saves.of == Some((player, game)) {
            self.earlier_saves.saves = saves;
        }
    }

    /// The focus of their page stays on a save that is there; without any, the page of the
    /// game takes its place.
    pub(super) fn settle_earlier_saves(&mut self) {
        let Some(options) = self.options() else {
            return;
        };
        let Some(GamePage::EarlierSaves(number)) = options.page else {
            return;
        };
        let saves = self.earlier_saves(options.game);
        if saves.iter().any(|save| save.number == number) {
            return;
        }
        let page = saves
            .first()
            .map(|save| GamePage::EarlierSaves(save.number));
        if let Some(options) = self.options_mut() {
            options.page = page;
        }
        // The save that the dialog asks about went.
        if let Screen::Home { dialog, .. }
        | Screen::QuickAccess {
            over: MenuOver::Home { dialog, .. },
            ..
        } = &mut self.screen
        {
            dialog.take_if(|dialog| dialog.confirm == Confirm::ReturnToSave);
        }
    }

    pub(super) fn act_earlier_saves(
        &mut self,
        mut options: Options,
        number: u64,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        options.page = match action {
            Act::Back => None,
            Act::Move(direction) => {
                let saves = self.earlier_saves(options.game).iter();
                let numbers: Vec<_> = saves.map(|save| save.number).collect();
                match vertical(&numbers, number, direction) {
                    Some(next) => Some(GamePage::EarlierSaves(next)),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            Act::Accept => {
                match self.blocked_by() {
                    // It goes on writing its save.
                    Some((open, closing)) if open == options.game => {
                        let kind = if closing {
                            NoticeKind::GameClosing
                        } else {
                            NoticeKind::CloseFirst
                        };
                        self.notify(kind, Subject::Game(open));
                    }
                    _ => self.ask(Confirm::ReturnToSave),
                }
                return Vec::new();
            }
        };
        self.screen = Screen::home(Some(options));
        Vec::new()
    }

    /// The save that a dialog asks to go on from.
    pub fn save_to_return_to(&self) -> Option<&EarlierSave> {
        let options = self.options()?;
        let Some(GamePage::EarlierSaves(number)) = options.page else {
            return None;
        };
        let mut saves = self.earlier_saves(options.game).iter();
        saves.find(|save| save.number == number)
    }

    /// The player confirmed it. The new list answers, which starts with the save that this one
    /// takes the place of.
    pub(super) fn return_to_save(&mut self) -> Vec<Effect> {
        let number = self.save_to_return_to().map(|save| save.number);
        self.dismiss_dialog();
        number
            .zip(self.earlier_saves.of)
            .map(|(number, (player, game))| {
                Effect::HomeDevices(Command::ReturnToSave(player, game, number))
            })
            .into_iter()
            .collect()
    }
}
