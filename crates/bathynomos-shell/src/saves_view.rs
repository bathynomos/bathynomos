//! The saves of games, as QML reads them.

use cxx_qt_lib::{QMap, QMapPair_QString_QVariant, QString, QVariant};

use crate::controller::unix_ms;
use crate::state::Shell;

/// One of the saves of a game between which the player chooses.
#[derive(Clone, PartialEq)]
pub struct SaveToChooseView {
    /// The name of the console that holds it; empty for this one.
    holder: String,
    /// When it was written, in milliseconds since the Unix epoch.
    written: i64,
    /// How long the game had been played, in seconds.
    played: i64,
}

impl SaveToChooseView {
    /// The rows of the dialog.
    pub fn all(shell: &Shell) -> Vec<Self> {
        (shell.saves_to_choose().iter())
            .map(|save| Self {
                holder: save.console.clone().unwrap_or_default(),
                written: unix_ms(save.written),
                played: i64::try_from(save.played.as_secs()).unwrap_or(i64::MAX),
            })
            .collect()
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        let mut save = QMap::default();
        let holder = QVariant::from(&QString::from(&self.holder));
        save.insert(QString::from("holder"), holder);
        for (name, value) in [("written", &self.written), ("played", &self.played)] {
            save.insert(QString::from(name), QVariant::from(value));
        }
        save
    }
}
