//! The part of the view that shows the page of a store (`docs/design/content.md`, "Stores").

use std::sync::Arc;

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use hearth_library::Hold;

use crate::bridge::controller::ffi;
use crate::controller::{map, maps, optional_index};
use crate::covers;
use crate::state::{
    Entry, NotListed, OfferStanding, Phase, Shell, StoreContent, StoreOption, StoreTab,
};
use crate::stores::Offer;

#[derive(Clone, PartialEq)]
pub struct StoreView {
    /// Whether it shows, rather than the list of the transfers over it.
    pub is_shown: bool,
    pub store: PageView,
    pub games: GamesView,
    pub marks: Vec<MarkView>,
    /// -1 without a game.
    pub focus: i32,
    pub options: OptionsView,
}

#[derive(Clone, PartialEq)]
pub struct PageView {
    name: String,
    player: String,
    content: ffi::StoreContent,
    /// Whether the store does not list what the account has now.
    is_behind: bool,
    /// Whether some of the games are on the console.
    has_tabs: bool,
    on_console: bool,
}

/// The games of the tab. A list as long as an account's is compared by what it is made of.
#[derive(Clone, PartialEq)]
pub struct GamesView {
    store: String,
    all: Option<Arc<[Offer]>>,
    /// Their ids, on the tab of those that are on the console.
    here: Option<Vec<hearth_games::GameId>>,
}

/// What the console has of the game at a place.
#[derive(Clone, PartialEq)]
pub struct MarkView {
    place: usize,
    standing: ffi::StoreStanding,
    /// Of its transfer, from 0 to 1.
    share: f64,
}

/// The options of the store, which stay as they were while they close.
#[derive(Clone, PartialEq)]
pub struct OptionsView {
    pub is_open: bool,
    pub entries: Vec<ffi::StoreOption>,
    pub focus: i32,
}

impl StoreView {
    pub fn of(shell: &Shell) -> Self {
        let id = shell.store().map(|store| store.id);
        let on_console = shell.store_tab() == StoreTab::OnConsole;
        let ids = || {
            let games = shell.store_games().into_iter();
            games.map(|offer| offer.id).collect()
        };
        Self {
            is_shown: shell.store_is_shown(),
            store: PageView {
                name: (shell.store()).map_or_else(String::new, |store| store.title.clone()),
                player: id
                    .and_then(|id| shell.store_player(&id))
                    .unwrap_or_default()
                    .to_owned(),
                content: content(shell.store_content()),
                is_behind: shell.store_not_listed().is_some(),
                has_tabs: shell.store_tabs().len() > 1,
                on_console,
            },
            games: GamesView {
                store: shell.store_recipe().unwrap_or_default().to_owned(),
                all: shell.store_offers(),
                here: on_console.then(ids),
            },
            marks: (shell.store_standings().into_iter())
                .filter_map(|(place, standing)| MarkView::of(shell, place, standing))
                .collect(),
            focus: optional_index(shell.store_focus()),
            options: OptionsView {
                is_open: shell.store_option().is_some(),
                entries: shell
                    .store_options()
                    .iter()
                    .map(|&shown| option(shown))
                    .collect(),
                focus: optional_index(shell.store_option().and_then(|focus| {
                    let mut options = shell.store_options().iter();
                    options.position(|option| *option == focus)
                })),
            },
        }
    }

    /// What closes keeps what it showed, to leave with it.
    pub fn after(mut self, before: &Self) -> Self {
        if !self.is_shown {
            let options = OptionsView {
                is_open: false,
                ..before.options.clone()
            };
            return Self {
                is_shown: false,
                options,
                ..before.clone()
            };
        }
        if !self.options.is_open {
            self.options = OptionsView {
                is_open: false,
                ..before.options.clone()
            };
        }
        self
    }

    /// What the console has of the games, by their places.
    pub fn marks_to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        let mut marks = QMap::<QMapPair_QString_QVariant>::default();
        for mark in &self.marks {
            let shown = map([
                ("standing", QVariant::from(&mark.standing.repr)),
                ("share", QVariant::from(&mark.share)),
            ]);
            let place = QString::from(mark.place.to_string().as_str());
            marks.insert(place, QVariant::from(&shown));
        }
        marks
    }
}

impl PageView {
    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("player", QVariant::from(&QString::from(&self.player))),
            ("content", QVariant::from(&self.content.repr)),
            ("behind", QVariant::from(&self.is_behind)),
            ("tabbed", QVariant::from(&self.has_tabs)),
            ("onConsole", QVariant::from(&self.on_console)),
        ])
    }
}

impl GamesView {
    pub fn to_qt(&self) -> QList<QVariant> {
        let all = self.all.iter().flat_map(|all| all.iter());
        let shown = all.filter(|offer| {
            let here = self.here.as_ref();
            here.is_none_or(|here| here.contains(&offer.id))
        });
        maps(shown.map(|offer| {
            let cover = offer.game.cover.as_deref();
            let cover = cover.map(|address| covers::of_store(&self.store, address));
            [
                ("name", QVariant::from(&QString::from(&offer.game.title))),
                (
                    "cover",
                    QVariant::from(&QString::from(&cover.unwrap_or_default())),
                ),
            ]
        }))
    }
}

impl MarkView {
    fn of(shell: &Shell, place: usize, standing: OfferStanding) -> Option<Self> {
        let (standing, share) = match standing {
            OfferStanding::NotHere => return None,
            OfferStanding::Here(game) if shell.suspended_game() == Some(game) => {
                (ffi::StoreStanding::StoreGameOpen, 0.0)
            }
            OfferStanding::Here(_) => (ffi::StoreStanding::StoreGameHere, 0.0),
            OfferStanding::Asked => (ffi::StoreStanding::StoreGameWaiting, 0.0),
            OfferStanding::Coming(id) => coming(shell.transfers().get(id)?),
        };
        Some(Self {
            place,
            standing,
            share,
        })
    }
}

fn coming(entry: &Entry) -> (ffi::StoreStanding, f64) {
    let standing = match (entry.transfer.hold, entry.phase) {
        (Some(Hold::Paused), _) => ffi::StoreStanding::StoreGamePaused,
        (Some(Hold::Needs(_) | Hold::Failed(_)), _) => ffi::StoreStanding::StoreGameStopped,
        (None, Phase::Copying | Phase::Installing) => ffi::StoreStanding::StoreGameComing,
        (None, Phase::Waiting | Phase::WaitingForOrigin) => ffi::StoreStanding::StoreGameWaiting,
    };
    (
        standing,
        share(entry.transfer.progress.received, entry.transfer.size),
    )
}

/// Of `size` bytes that may not be known yet, from 0 to 1.
#[expect(clippy::cast_precision_loss, reason = "a bar shows no more")]
fn share(received: u64, size: u64) -> f64 {
    if size == 0 {
        0.0
    } else {
        (received as f64 / size as f64).min(1.0)
    }
}

fn content(content: Option<StoreContent>) -> ffi::StoreContent {
    match content {
        None | Some(StoreContent::Waiting) => ffi::StoreContent::StoreWaiting,
        Some(StoreContent::SignedOut) => ffi::StoreContent::StoreSignedOut,
        Some(StoreContent::Games) => ffi::StoreContent::StoreGames,
        Some(StoreContent::NoGames(why)) => match why {
            NotListed::NotConnected => ffi::StoreContent::StoreNotConnected,
            NotListed::Unanswered => ffi::StoreContent::StoreSilent,
            NotListed::SessionEnded => ffi::StoreContent::StoreSessionEnded,
            NotListed::Failed => ffi::StoreContent::StoreFailed,
        },
    }
}

fn option(option: StoreOption) -> ffi::StoreOption {
    match option {
        StoreOption::SignOut => ffi::StoreOption::SignOutOfStore,
        StoreOption::Remove => ffi::StoreOption::RemoveStore,
    }
}

/// The stores on the page "Add", in the order of its rows, with the player who is signed in.
pub fn rows(shell: &Shell) -> Vec<(String, Option<String>)> {
    let stores = shell.library().stores().iter();
    stores
        .map(|store| {
            let player = shell.store_player(&store.id).map(str::to_owned);
            (store.title.clone(), player)
        })
        .collect()
}
