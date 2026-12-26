//! The part of the view that shows what the details of a game lead to: its earlier saves, and
//! the devices that it can be sent to (`docs/design/content.md`, "Game details").

use cxx_qt_lib::{QList, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{QVariantMap, ShellController, list, map, maps, optional_index, unix_ms};
use crate::home_devices::{EarlierSave, Seen};
use crate::state::{DetailsRow, GamePage, Shell};

#[derive(Clone, PartialEq)]
pub struct GameDetailsView {
    pub is_open: bool,
    rows: Vec<ffi::DetailsRow>,
    /// The focused one of the page that shows.
    focus: i32,
    saves_are_open: bool,
    saves: Vec<SaveView>,
    /// The one that a dialog asks to go back to.
    asked: Option<SaveView>,
    receivers_are_open: bool,
    receivers: Vec<ReceiverView>,
}

#[derive(Clone, PartialEq)]
struct SaveView {
    /// The name of the console that wrote it; empty for this one.
    holder: String,
    /// In milliseconds since the Unix epoch.
    written: i64,
    /// How long the game had been played, in seconds.
    played: i64,
}

#[derive(Clone, PartialEq)]
struct ReceiverView {
    name: String,
    /// In milliseconds since the Unix epoch; 0 for now, and -1 when it never answered.
    seen: i64,
}

impl GameDetailsView {
    pub fn of(shell: &Shell) -> Self {
        let options = shell.options();
        let page = options.and_then(|options| options.page);
        let game = options.map(|options| options.game);
        let rows = game.map_or_else(Vec::new, |game| shell.details_rows(game));
        let saves = game.map_or(&[][..], |game| shell.earlier_saves(game));
        let receivers = shell.receivers();
        Self {
            is_open: matches!(page, Some(GamePage::Details(_))),
            focus: optional_index(match page {
                Some(GamePage::Details(_)) => options
                    .and_then(|options| shell.details_row(&options))
                    .and_then(|focused| rows.iter().position(|&row| row == focused)),
                Some(GamePage::EarlierSaves(number)) => {
                    saves.iter().position(|save| save.number == number)
                }
                Some(GamePage::SendTo(id)) => {
                    receivers.iter().position(|receiver| receiver.id == id)
                }
                _ => None,
            }),
            rows: rows.into_iter().map(details_row).collect(),
            saves_are_open: matches!(page, Some(GamePage::EarlierSaves(_))),
            saves: saves.iter().map(SaveView::of).collect(),
            asked: shell.save_to_return_to().map(SaveView::of),
            receivers_are_open: matches!(page, Some(GamePage::SendTo(_))),
            receivers: receivers
                .into_iter()
                .map(|receiver| ReceiverView {
                    name: receiver.name.to_owned(),
                    seen: match receiver.seen {
                        Seen::Now => 0,
                        Seen::At(time) => unix_ms(time),
                        Seen::Never => -1,
                    },
                })
                .collect(),
        }
    }

    /// As it follows `before`: the dialog about a save keeps what it says while it fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.asked.is_none() {
            self.asked.clone_from(&before.asked);
        }
        self
    }
}

impl SaveView {
    fn of(save: &EarlierSave) -> Self {
        Self {
            holder: save.console.clone().unwrap_or_default(),
            written: unix_ms(save.written),
            played: i64::try_from(save.played.as_secs()).unwrap_or(i64::MAX),
        }
    }

    fn entries(&self) -> [(&'static str, QVariant); 3] {
        [
            ("holder", QVariant::from(&QString::from(&self.holder))),
            ("written", QVariant::from(&self.written)),
            ("played", QVariant::from(&self.played)),
        ]
    }
}

impl ReceiverView {
    fn entries(&self) -> [(&'static str, QVariant); 2] {
        [
            ("name", QVariant::from(&QString::from(&self.name))),
            ("seen", QVariant::from(&self.seen)),
        ]
    }
}

fn details_row(row: DetailsRow) -> ffi::DetailsRow {
    match row {
        DetailsRow::EarlierSaves => ffi::DetailsRow::EarlierSavesRow,
        DetailsRow::Send => ffi::DetailsRow::SendGameRow,
        DetailsRow::Remove => ffi::DetailsRow::RemoveGameRow,
    }
}

impl ShellController {
    pub(crate) fn details_open(&self) -> bool {
        self.game_details_view().is_open
    }

    pub(crate) fn details_rows(&self) -> QList<i32> {
        list(self.game_details_view().rows.iter().map(|row| row.repr))
    }

    pub(crate) fn details_focus(&self) -> i32 {
        self.game_details_view().focus
    }

    pub(crate) fn earlier_saves_open(&self) -> bool {
        self.game_details_view().saves_are_open
    }

    pub(crate) fn earlier_saves(&self) -> QList<QVariant> {
        maps(self.game_details_view().saves.iter().map(SaveView::entries))
    }

    pub(crate) fn save_to_return_to(&self) -> QVariantMap {
        let asked = self.game_details_view().asked.as_ref();
        asked.map(|save| map(save.entries())).unwrap_or_default()
    }

    pub(crate) fn receivers_open(&self) -> bool {
        self.game_details_view().receivers_are_open
    }

    pub(crate) fn receivers(&self) -> QList<QVariant> {
        maps(
            self.game_details_view()
                .receivers
                .iter()
                .map(ReceiverView::entries),
        )
    }
}
