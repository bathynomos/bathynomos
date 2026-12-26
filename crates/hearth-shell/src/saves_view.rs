//! The saves of games, as QML reads them.

use std::time::SystemTime;

use cxx_qt_lib::{QMap, QMapPair_QString_QVariant, QString, QVariant};
use hearth_games::GameId;

use crate::controller::unix_ms;
use crate::state::{SavesToChoose, Shell};

/// One of the saves of a game between which the player chooses.
#[derive(Clone, PartialEq)]
pub struct SaveToChooseView {
    /// The name of the console or of the store that holds it; empty for this console.
    holder: String,
    /// When it was written, in milliseconds since the Unix epoch, if it is known.
    written: Option<i64>,
    /// How long the game had been played, in seconds, if it is known.
    played: Option<i64>,
}

impl SaveToChooseView {
    /// Those of the game at the place `game` of the library, as the rows of the dialog.
    pub fn all(shell: &Shell, game: usize) -> Option<Vec<Self>> {
        let of_store = |holder: String, written: Option<SystemTime>| Self {
            holder,
            written: written.map(unix_ms),
            played: None,
        };
        Some(match shell.saves_to_choose()? {
            SavesToChoose::Store(saves) => {
                let store = &shell.library().get(game)?.store.as_ref()?.game.store;
                let store = shell.library().store(&GameId::of_recipe(store))?;
                vec![
                    of_store(String::new(), Some(saves.console)),
                    of_store(store.title.clone(), saves.store.written),
                ]
            }
            SavesToChoose::Home(saves) => saves
                .iter()
                .map(|save| Self {
                    holder: save.console.clone().unwrap_or_default(),
                    written: Some(unix_ms(save.written)),
                    played: i64::try_from(save.played.as_secs()).ok(),
                })
                .collect(),
        })
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        let mut save = QMap::default();
        let holder = QVariant::from(&QString::from(&self.holder));
        save.insert(QString::from("holder"), holder);
        for (name, value) in [("written", &self.written), ("played", &self.played)] {
            if let Some(value) = value {
                save.insert(QString::from(name), QVariant::from(value));
            }
        }
        save
    }
}
