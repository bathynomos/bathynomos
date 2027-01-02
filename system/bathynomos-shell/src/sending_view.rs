//! What the view shows of the games that go from a console to another (`docs/design/content.md`,
//! "Send a game" and "A game that another console sends").

use cxx_qt_lib::{QList, QString, QVariant};

use crate::controller::{QVariantMap, ShellController, map, maps};
use crate::elsewhere_view::url;
use crate::home_devices::ProposedGame;
use crate::my_devices_view::seen;
use crate::state::{Receiver, Shell};

#[derive(Clone, PartialEq)]
pub struct SendingView {
    receivers: Vec<ReceiverView>,
    proposed: Option<ProposedGame>,
}

#[derive(Clone, PartialEq)]
struct ReceiverView {
    name: String,
    /// In milliseconds since the Unix epoch, 0 while it answers; none if it never did.
    seen: Option<i64>,
}

impl ReceiverView {
    fn of(receiver: Receiver<'_>) -> Self {
        Self {
            name: receiver.name.to_owned(),
            seen: seen(receiver.seen),
        }
    }
}

impl SendingView {
    pub fn of(shell: &Shell) -> Self {
        Self {
            receivers: shell.offered_receivers().map(ReceiverView::of).collect(),
            proposed: shell.proposed_game().cloned(),
        }
    }

    /// As it follows `before`: what the dialog says of a game stands while it fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.proposed.is_none() {
            self.proposed.clone_from(&before.proposed);
        }
        self
    }
}

impl ShellController {
    pub(crate) fn receivers(&self) -> QList<QVariant> {
        maps(self.sending_view().receivers.iter().map(|receiver| {
            [
                ("name", QVariant::from(&QString::from(&receiver.name))),
                ("seen", QVariant::from(&receiver.seen.unwrap_or(-1))),
            ]
        }))
    }

    pub(crate) fn proposed_game(&self) -> QVariantMap {
        let Some(game) = &self.sending_view().proposed else {
            return QVariantMap::default();
        };
        let cover = game.cover.as_deref().and_then(|cover| cover.to_str());
        map([
            ("console", QVariant::from(&QString::from(&game.console))),
            ("title", QVariant::from(&QString::from(&game.title))),
            ("cover", QVariant::from(&url(cover))),
            ("size", QVariant::from(&(game.size as f64))),
        ])
    }
}
