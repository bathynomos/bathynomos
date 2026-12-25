//! The part of the view that shows the page of a store (`docs/design/content.md`, "Stores").

use std::sync::Arc;

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use hearth_games::GameId;
use hearth_library::Hold;

use crate::bridge::controller::ffi;
use crate::controller::{index, map, maps, optional_index, unix_ms};
use crate::covers;
use crate::state::{
    Entry, NotListed, OfferStanding, Phase, Shell, SignInStep, StoreContent, StoreOption, StoreTab,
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
    content: ffi::StoreContent,
    /// Whether the store does not list what the account has now.
    is_behind: bool,
    /// How many tabs show; one without a game on the console.
    tabs: i32,
    tab: i32,
}

/// The games of the tab. A list as long as an account's is compared by what it is made of.
#[derive(Clone, PartialEq)]
pub struct GamesView {
    store: String,
    all: Option<Arc<[Offer]>>,
    /// The ids of those that show, on a tab that leaves some out.
    some: Option<Vec<GameId>>,
}

/// What the console has of the game at a place.
#[derive(Clone, PartialEq)]
pub struct MarkView {
    place: usize,
    standing: ffi::StoreStanding,
    /// Of its transfer, from 0 to 1.
    share: f64,
}

/// One of the saves of a game between which the player chooses.
#[derive(Clone, PartialEq)]
pub struct SaveToChooseView {
    /// The name of the store that holds it, unless the console does.
    store: Option<String>,
    /// When it was written, in milliseconds since the Unix epoch, if the store says so.
    written: Option<i64>,
}

/// The options of a store, over its page or its row on "Add". They stay as they were while they
/// close.
#[derive(Clone, PartialEq)]
pub struct OptionsView {
    pub is_open: bool,
    pub store: String,
    /// The one signed in there; empty without one.
    pub player: String,
    pub entries: Vec<ffi::StoreOption>,
    pub focus: i32,
}

impl StoreView {
    pub fn of(shell: &Shell) -> Self {
        let tab = shell.store_tab();
        let ids = || {
            let games = shell.store_games().into_iter();
            games.map(|offer| offer.id).collect()
        };
        Self {
            is_shown: shell.store_is_shown(),
            store: PageView {
                name: (shell.store()).map_or_else(String::new, |store| store.title.clone()),
                content: content(shell.store_content()),
                is_behind: shell.store_not_listed().is_some(),
                tabs: index(shell.store_tabs().len()),
                tab: optional_index(shell.store_tabs().iter().position(|&shown| shown == tab)),
            },
            games: GamesView {
                store: shell.store_recipe().unwrap_or_default().to_owned(),
                all: shell.store_offers(),
                some: (tab != StoreTab::All).then(ids),
            },
            marks: (shell.store_standings().into_iter())
                .filter_map(|(place, standing)| MarkView::of(shell, place, standing))
                .collect(),
            focus: optional_index(shell.store_focus()),
            options: OptionsView::of(shell),
        }
    }

    /// What closes keeps what it showed, to leave with it.
    pub fn after(mut self, before: &Self) -> Self {
        if !self.options.is_open {
            self.options = OptionsView {
                is_open: false,
                ..before.options.clone()
            };
        }
        if self.is_shown {
            return self;
        }
        Self {
            is_shown: false,
            options: self.options,
            ..before.clone()
        }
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

impl OptionsView {
    fn of(shell: &Shell) -> Self {
        let store = shell.store_of_options();
        let player = store.and_then(|store| shell.store_player(&store.id));
        let entries = shell.store_options().iter();
        let focus = shell.store_option();
        Self {
            is_open: focus.is_some(),
            store: store.map_or_else(String::new, |store| store.title.clone()),
            player: player.unwrap_or_default().to_owned(),
            entries: entries.clone().map(|&shown| option(shown)).collect(),
            focus: optional_index(entries.clone().position(|&entry| Some(entry) == focus)),
        }
    }
}

impl SaveToChooseView {
    /// Those of the game at the place `game` of the library, as the rows of the dialog.
    pub fn all(shell: &Shell, game: usize) -> Option<Vec<Self>> {
        let saves = shell.different_saves()?;
        let store = &shell.library().get(game)?.store.as_ref()?.game.store;
        let store = shell.library().store(&GameId::of_recipe(store))?;
        let console = Self {
            store: None,
            written: Some(unix_ms(saves.console)),
        };
        let store = Self {
            store: Some(store.title.clone()),
            written: saves.store.written.map(unix_ms),
        };
        Some(vec![console, store])
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        let mut save = QMap::default();
        if let Some(store) = &self.store {
            let store = QVariant::from(&QString::from(store));
            save.insert(QString::from("store"), store);
        }
        if let Some(written) = &self.written {
            save.insert(QString::from("written"), QVariant::from(written));
        }
        save
    }
}

impl PageView {
    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("content", QVariant::from(&self.content.repr)),
            ("behind", QVariant::from(&self.is_behind)),
            ("tabs", QVariant::from(&self.tabs)),
            ("tab", QVariant::from(&self.tab)),
        ])
    }
}

impl GamesView {
    pub fn to_qt(&self) -> QList<QVariant> {
        let all = self.all.iter().flat_map(|all| all.iter());
        let shown = all.filter(|offer| {
            let some = self.some.as_ref();
            some.is_none_or(|some| some.contains(&offer.id))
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
            OfferStanding::Older(_) => (ffi::StoreStanding::StoreGameOlder, 0.0),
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
        (None, Phase::Copying | Phase::Open | Phase::Installing) => {
            ffi::StoreStanding::StoreGameComing
        }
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
        Some(StoreContent::SigningIn(SignInStep::Opening)) => ffi::StoreContent::StorePageOpening,
        Some(StoreContent::SigningIn(SignInStep::Checking)) => ffi::StoreContent::StoreSigningIn,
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

/// A store on the page "Add".
#[derive(Clone, PartialEq)]
pub struct RowView {
    name: String,
    /// The one who is signed in there.
    player: Option<String>,
    /// How many games of the console it has a newer version of.
    updates: usize,
}

/// The stores on the page "Add", in the order of its rows.
pub fn rows(shell: &Shell) -> Vec<RowView> {
    let stores = shell.library().stores().iter();
    stores
        .map(|store| RowView {
            name: store.title.clone(),
            player: shell.store_player(&store.id).map(str::to_owned),
            updates: shell.newer_in_store(&store.id).len(),
        })
        .collect()
}

pub fn rows_to_qt(rows: &[RowView]) -> QList<QVariant> {
    maps(rows.iter().map(|row| {
        let player = row.player.as_deref();
        [
            ("name", QVariant::from(&QString::from(&row.name))),
            ("signedIn", QVariant::from(&player.is_some())),
            (
                "player",
                QVariant::from(&QString::from(player.unwrap_or_default())),
            ),
            ("updates", QVariant::from(&index(row.updates))),
        ]
    }))
}
