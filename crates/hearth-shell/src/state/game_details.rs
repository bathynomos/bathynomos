//! The page of the details of a game, and those that it opens: its earlier saves, and the
//! devices that it can be sent to (`docs/design/content.md`, "Game details").

use hearth_games::{GameId, ProfileId};

use super::add::vertical;
use super::options::{DetailsRow, GamePage, Options};
use super::{Act, Confirm, Effect, MenuOver, NoticeKind, Screen, Shell, Subject};
use crate::home_devices::{Command, DeviceId, EarlierSave, Seen};

/// The earlier saves of the game whose details show.
#[derive(Debug, Clone, Default)]
pub(super) struct EarlierSaves {
    /// Whose they are, once they were asked for.
    of: Option<(ProfileId, GameId)>,
    saves: Vec<EarlierSave>,
}

/// A device that a game can be sent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receiver<'a> {
    pub id: DeviceId,
    pub name: &'a str,
    pub seen: Seen,
}

impl Shell {
    /// The rows of the details of `game` that take the focus.
    pub fn details_rows(&self, game: usize) -> Vec<DetailsRow> {
        [
            (
                DetailsRow::EarlierSaves,
                !self.earlier_saves(game).is_empty(),
            ),
            (DetailsRow::Send, self.can_send(game)),
            (DetailsRow::Remove, self.is_removable(game)),
        ]
        .into_iter()
        .filter_map(|(row, shows)| shows.then_some(row))
        .collect()
    }

    /// The focused row: the first one, until the player moves.
    pub fn details_row(&self, options: &Options) -> Option<DetailsRow> {
        let Some(GamePage::Details(chosen)) = options.page else {
            return None;
        };
        let rows = self.details_rows(options.game);
        chosen
            .filter(|row| rows.contains(row))
            .or(rows.first().copied())
    }

    /// Those of the current player, the last one first.
    pub fn earlier_saves(&self, game: usize) -> &[EarlierSave] {
        let game = self.library.get(game).map(|game| game.id);
        match self.earlier_saves.of {
            Some((player, of)) if Some(player) == self.profiles.current() && Some(of) == game => {
                &self.earlier_saves.saves
            }
            _ => &[],
        }
    }

    /// The devices of the home, then the consoles of friends.
    pub fn receivers(&self) -> Vec<Receiver<'_>> {
        let home = self.home_devices();
        let devices = home
            .devices
            .iter()
            .map(|it| (it.id, it.name.as_str(), it.seen));
        let friends = home
            .friends
            .iter()
            .map(|it| (it.id, it.name.as_str(), it.seen));
        devices
            .chain(friends)
            .map(|(id, name, seen)| Receiver { id, name, seen })
            .collect()
    }

    /// Whether the files of `game` are here, and the player's to give: a store gives its games
    /// again, and a catalogue its programs.
    fn can_send(&self, game: usize) -> bool {
        !self.receivers().is_empty()
            && self.missing_drive(game).is_none()
            && self
                .library
                .get(game)
                .is_some_and(|game| game.store.is_none() && game.program.is_none())
    }

    /// The details of `game` open: what they show of its saves is asked for.
    pub(super) fn read_earlier_saves(&mut self, game: usize) -> Vec<Effect> {
        let id = self.library.get(game).map(|game| game.id);
        let (Some(player), Some(game), true) =
            (self.profiles.current(), id, self.my_devices.is_known())
        else {
            return Vec::new();
        };
        self.earlier_saves = EarlierSaves {
            of: Some((player, game)),
            saves: Vec::new(),
        };
        vec![Effect::HomeDevices(Command::ReadEarlierSaves(player, game))]
    }

    pub(super) fn earlier_saves_reported(
        &mut self,
        player: ProfileId,
        game: GameId,
        saves: Vec<EarlierSave>,
    ) {
        if self.earlier_saves.of != Some((player, game)) {
            return;
        }
        self.earlier_saves.saves = saves;
        self.settle_game_page();
    }

    /// The focus stays on a row that is there; a page without any gives the details back.
    pub(super) fn settle_game_page(&mut self) {
        let Some(options) = self.options() else {
            return;
        };
        let page = match options.page {
            Some(GamePage::EarlierSaves(number)) => {
                let saves = self.earlier_saves(options.game);
                let is_there = saves.iter().any(|save| save.number == number);
                match saves.first() {
                    Some(first) => Some(GamePage::EarlierSaves(if is_there {
                        number
                    } else {
                        first.number
                    })),
                    None => Some(GamePage::Details(None)),
                }
            }
            Some(GamePage::SendTo(id)) => {
                let receivers = self.receivers();
                let is_there = receivers.iter().any(|receiver| receiver.id == id);
                match receivers.first().filter(|_| self.can_send(options.game)) {
                    Some(first) => Some(GamePage::SendTo(if is_there { id } else { first.id })),
                    None => Some(GamePage::Details(None)),
                }
            }
            page => page,
        };
        if page == options.page {
            return;
        }
        if let Some(options) = self.options_mut() {
            options.page = page;
        }
        // The save that a dialog asks about went.
        if let Screen::Home { dialog, .. }
        | Screen::QuickAccess {
            over: MenuOver::Home { dialog, .. },
            ..
        } = &mut self.screen
        {
            dialog.take_if(|dialog| dialog.confirm == Confirm::ReturnToSave);
        }
    }

    pub(super) fn act_details(
        &mut self,
        mut options: Options,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        let row = self.details_row(&options);
        match action {
            Act::Back => options.page = None,
            Act::Move(direction) => {
                let rows = self.details_rows(options.game);
                match row.and_then(|row| vertical(&rows, row, direction)) {
                    Some(next) => options.page = Some(GamePage::Details(Some(next))),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            Act::Accept => match row {
                Some(DetailsRow::EarlierSaves) => {
                    let first = self.earlier_saves(options.game).first();
                    options.page = first.map(|save| GamePage::EarlierSaves(save.number));
                }
                Some(DetailsRow::Send) => match self.receivers()[..] {
                    [one] => return self.send_game(options.game, one.id),
                    [first, ..] => options.page = Some(GamePage::SendTo(first.id)),
                    [] => return Vec::new(),
                },
                Some(DetailsRow::Remove) => {
                    self.ask(Confirm::RemoveGame { game: options.game });
                    return Vec::new();
                }
                None => return Vec::new(),
            },
        }
        self.screen = Screen::home(Some(options));
        Vec::new()
    }

    pub(super) fn act_earlier_saves(
        &mut self,
        mut options: Options,
        number: u64,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        options.page = match action {
            Act::Back => Some(GamePage::Details(Some(DetailsRow::EarlierSaves))),
            Act::Move(direction) => {
                let saves = self.earlier_saves(options.game).iter();
                let numbers: Vec<_> = saves.map(|save| save.number).collect();
                match vertical(&numbers, number, direction) {
                    Some(next) => Some(GamePage::EarlierSaves(next)),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            // The game that is open goes on writing its save.
            Act::Accept => {
                match self.blocked_by() {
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

    /// The save that a dialog asks to go back to.
    pub fn save_to_return_to(&self) -> Option<&EarlierSave> {
        let options = self.options()?;
        match options.page {
            Some(GamePage::EarlierSaves(number)) => {
                (self.earlier_saves(options.game).iter()).find(|save| save.number == number)
            }
            _ => None,
        }
    }

    /// The player confirmed it. What answers tells the new list, in which the save that this one
    /// replaces is the first.
    pub(super) fn return_to_save(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let number = self.save_to_return_to().map(|save| save.number);
        let (Some(number), Some((player, game))) = (number, self.earlier_saves.of) else {
            return Vec::new();
        };
        vec![Effect::HomeDevices(Command::ReturnToSave(
            player, game, number,
        ))]
    }

    pub(super) fn act_send_to(
        &mut self,
        mut options: Options,
        to: DeviceId,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        options.page = match action {
            Act::Back => Some(GamePage::Details(Some(DetailsRow::Send))),
            Act::Move(direction) => {
                let ids: Vec<_> = self.receivers().iter().map(|one| one.id).collect();
                match vertical(&ids, to, direction) {
                    Some(next) => Some(GamePage::SendTo(next)),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            Act::Accept => return self.send_game(options.game, to),
        };
        self.screen = Screen::home(Some(options));
        Vec::new()
    }

    /// What answers tells the player whether the device takes it.
    fn send_game(&mut self, game: usize, to: DeviceId) -> Vec<Effect> {
        let receivers = self.receivers();
        let (Some(receiver), Some(id)) = (
            receivers.iter().find(|receiver| receiver.id == to),
            self.library.get(game).map(|game| game.id),
        ) else {
            return Vec::new();
        };
        if receiver.seen == Seen::Now {
            return vec![Effect::HomeDevices(Command::SendGame(id, to))];
        }
        let name = receiver.name.to_owned();
        self.notify(NoticeKind::ReceiverIsOff(name), Subject::HomeDevices);
        Vec::new()
    }
}
