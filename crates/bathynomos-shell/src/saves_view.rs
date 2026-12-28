//! What the view shows of the saves of a game: those that the player chooses between
//! (`docs/design/experience.md`, "Start a game") and the earlier ones
//! (`docs/design/content.md`, "Earlier saves").

use std::time::{Duration, SystemTime};

use cxx_qt_lib::{QList, QString, QVariant};

use crate::controller::{QVariantMap, ShellController, map, maps, optional_index, unix_ms};
use crate::home_devices::EarlierSave;
use crate::state::{GamePage, Shell};

/// One save, as the player tells it from the others.
#[derive(Clone, PartialEq)]
pub struct SaveView {
    /// The name of the console that wrote it; empty for this one.
    holder: String,
    /// When it was written, in milliseconds since the Unix epoch.
    written: i64,
    /// How long the game had been played, in seconds.
    played: i64,
    /// Whether it says that the save was deleted there.
    is_deletion: bool,
}

impl SaveView {
    fn new(console: Option<&str>, written: SystemTime, played: Duration) -> Self {
        Self {
            holder: console.unwrap_or_default().to_owned(),
            written: unix_ms(written),
            played: i64::try_from(played.as_secs()).unwrap_or(i64::MAX),
            is_deletion: false,
        }
    }

    fn earlier(save: &EarlierSave) -> Self {
        Self::new(save.console.as_deref(), save.written, save.played)
    }

    /// The rows of the dialog that asks which one to go on from.
    pub fn to_choose(shell: &Shell) -> Vec<Self> {
        (shell.saves_to_choose().iter())
            .map(|save| Self {
                is_deletion: save.is_deletion,
                ..Self::new(save.console.as_deref(), save.written, save.played)
            })
            .collect()
    }

    #[cfg(test)]
    pub fn is_deletion(&self) -> bool {
        self.is_deletion
    }

    pub fn entries(&self) -> [(&'static str, QVariant); 4] {
        [
            ("holder", QVariant::from(&QString::from(&self.holder))),
            ("written", QVariant::from(&self.written)),
            ("played", QVariant::from(&self.played)),
            ("deletion", QVariant::from(&self.is_deletion)),
        ]
    }
}

/// The page of the earlier saves of a game.
#[derive(Clone, PartialEq)]
pub struct EarlierSavesView {
    is_open: bool,
    focus: i32,
    saves: Vec<SaveView>,
    /// The one that a dialog asks to go on from.
    asked: Option<SaveView>,
}

impl EarlierSavesView {
    pub fn of(shell: &Shell) -> Self {
        let options = shell.options();
        let saves = options.map_or(&[][..], |options| shell.earlier_saves(options.game));
        let focused = options.and_then(|options| match options.page? {
            GamePage::EarlierSaves(number) => Some(number),
            GamePage::Buttons(_) => None,
        });
        let position = |number| saves.iter().position(|save| save.number == number);
        Self {
            is_open: focused.is_some(),
            focus: optional_index(focused.and_then(position)),
            saves: saves.iter().map(SaveView::earlier).collect(),
            asked: shell.save_to_return_to().map(SaveView::earlier),
        }
    }

    /// As it follows `before`: what the dialog says of a save stands while it fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.asked.is_none() {
            self.asked.clone_from(&before.asked);
        }
        self
    }
}

impl ShellController {
    pub(crate) fn earlier_saves_open(&self) -> bool {
        self.earlier_saves_view().is_open
    }

    pub(crate) fn earlier_saves_focus(&self) -> i32 {
        self.earlier_saves_view().focus
    }

    pub(crate) fn earlier_saves(&self) -> QList<QVariant> {
        maps(
            self.earlier_saves_view()
                .saves
                .iter()
                .map(SaveView::entries),
        )
    }

    pub(crate) fn save_to_return_to(&self) -> QVariantMap {
        let asked = self.earlier_saves_view().asked.as_ref();
        asked.map(|save| map(save.entries())).unwrap_or_default()
    }
}
