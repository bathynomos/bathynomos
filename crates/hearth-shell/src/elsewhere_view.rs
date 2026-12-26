//! The part of the view that shows "All my games": what the other devices of the home have
//! (`docs/design/content.md`, "All my games").

use std::sync::Arc;

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QUrl, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{QVariantMap, TransferView, index, map, maps, optional_index, unix_ms};
use crate::home_devices::{DeviceKind, ElsewhereGame, ElsewhereVersion, Seen};
use crate::state::{ElsewhereOption, ElsewhereRow, ElsewhereStanding, ElsewhereTab, Listed, Shell};
use crate::store_view::share;

#[derive(Clone, PartialEq)]
pub struct ElsewhereView {
    /// Whether it shows, rather than the list of the transfers over it.
    pub is_shown: bool,
    pub tab: ffi::ElsewhereTab,
    pub is_filtered: bool,
    /// Whether this console shares with no other device.
    pub is_alone: bool,
    pub games: Arc<[ElsewhereGame]>,
    /// What is told of the games that are not simply to download, by their places.
    pub marks: Vec<MarkView>,
    pub rows: Vec<RowView>,
    /// The games of the rows, one row after the other, or those of the grid.
    pub order: Vec<i32>,
    /// The focused tile of each row.
    pub row_focuses: Vec<i32>,
    /// The focused row; -1 in a grid.
    pub row: i32,
    /// The focused tile, in its row or in the grid; -1 without one.
    pub focus: i32,
    pub game: Option<GameView>,
    pub options: OptionsView,
    pub details: DetailsView,
}

#[derive(Clone, PartialEq)]
pub struct MarkView {
    place: usize,
    standing: ffi::ElsewhereStanding,
    /// Of its transfer, from 0 to 1.
    share: f64,
}

#[derive(Clone, PartialEq)]
pub struct RowView {
    row: ffi::ElsewhereRow,
    /// Of its games in the order.
    first: i32,
    count: i32,
    /// Those that it leads to as well.
    total: i32,
}

/// The focused game.
#[derive(Clone, PartialEq)]
pub struct GameView {
    name: String,
    cover: Option<String>,
    system: Option<ffi::System>,
    standing: ffi::ElsewhereStanding,
    holder: HolderView,
    /// Of its smallest version.
    size: f64,
    played: Option<PlayView>,
    versions: Vec<VersionView>,
    transfer: Option<TransferView>,
}

/// The device to name for a game.
#[derive(Clone, PartialEq, Default)]
struct HolderView {
    name: String,
    is_on: bool,
    is_server: bool,
}

#[derive(Clone, PartialEq)]
struct PlayView {
    console: String,
    /// In milliseconds since the Unix epoch.
    last: i64,
    seconds: f64,
}

#[derive(Clone, PartialEq)]
struct VersionView {
    size: f64,
    added: i64,
    holder: HolderView,
    standing: ffi::ElsewhereStanding,
}

/// The options of the focused game, which stay as they were while they close.
#[derive(Clone, PartialEq)]
pub struct OptionsView {
    pub is_open: bool,
    pub game: Option<GameView>,
    pub entries: Vec<ffi::ElsewhereOption>,
    pub focus: i32,
}

/// The page of its details, which keeps what it showed while it leaves.
#[derive(Clone, PartialEq)]
pub struct DetailsView {
    pub is_open: bool,
    pub game: Option<GameView>,
    pub focus: i32,
}

impl ElsewhereView {
    pub fn of(shell: &Shell) -> Self {
        let games = shell.elsewhere_games();
        let is_open = shell.elsewhere_open();
        let shown = shell.elsewhere_rows();
        let tab = shell.elsewhere_tab();
        let on_rows = is_open && tab == ElsewhereTab::Selection;
        let mut first = 0;
        let mut rows = Vec::new();
        for (kind, of_row) in &shown {
            let count = index(of_row.len());
            rows.push(RowView {
                row: row(*kind),
                first,
                count,
                total: index(shell.elsewhere_row_total(*kind)),
            });
            first += count;
        }
        let order: Vec<_> = if on_rows {
            (shown.iter().flat_map(|(_, games)| games.iter()))
                .map(|&game| index(game))
                .collect()
        } else {
            (shell.elsewhere_grid().iter())
                .map(|&game| index(game))
                .collect()
        };
        let marks = if is_open {
            (games.iter().enumerate())
                .filter_map(|(place, game)| MarkView::of(shell, place, game))
                .collect()
        } else {
            Vec::new()
        };
        let game = (shell.elsewhere_game()).map(|game| GameView::of(shell, game));
        let details_open = shell.elsewhere_details_open();
        Self {
            is_shown: shell.elsewhere_is_shown(),
            tab: match tab {
                ElsewhereTab::Selection => ffi::ElsewhereTab::SelectionTab,
                ElsewhereTab::All => ffi::ElsewhereTab::EveryGameTab,
                ElsewhereTab::Available => ffi::ElsewhereTab::AvailableTab,
            },
            is_filtered: shell.elsewhere_is_filtered(),
            is_alone: shell.shares_with_none(),
            games: Arc::clone(games),
            marks,
            row_focuses: (shown.iter())
                .map(|&(row, _)| optional_index(shell.elsewhere_row_focus(row)))
                .collect(),
            row: optional_index(
                shell
                    .elsewhere_row()
                    .filter(|_| on_rows)
                    .and_then(|focused| shown.iter().position(|&(row, _)| row == focused)),
            ),
            rows,
            order,
            focus: optional_index(shell.elsewhere_focus()),
            options: OptionsView::of(shell, game.as_ref()),
            details: DetailsView {
                is_open: details_open,
                game: game.clone().filter(|_| details_open),
                focus: optional_index(shell.elsewhere_version()),
            },
            game,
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
        if !self.details.is_open {
            self.details = DetailsView {
                is_open: false,
                ..before.details.clone()
            };
        }
        if self.is_shown {
            return self;
        }
        Self {
            is_shown: false,
            games: self.games,
            options: self.options,
            details: self.details,
            ..before.clone()
        }
    }

    /// Whether more than the games and their order differs from `after`.
    pub fn shows_other_than(&self, after: &Self) -> bool {
        (
            (self.is_shown, self.tab, self.is_filtered, self.is_alone),
            (self.row, self.focus, &self.row_focuses),
            (&self.game, &self.options, &self.details),
        ) != (
            (after.is_shown, after.tab, after.is_filtered, after.is_alone),
            (after.row, after.focus, &after.row_focuses),
            (&after.game, &after.options, &after.details),
        )
    }

    pub fn games_to_qt(&self) -> QList<QVariant> {
        maps(self.games.iter().map(|game| {
            let cover = game.cover.as_deref().and_then(|cover| cover.to_str());
            [
                ("name", QVariant::from(&QString::from(&game.title))),
                ("cover", QVariant::from(&url(cover))),
            ]
        }))
    }

    pub fn marks_to_qt(&self) -> QVariantMap {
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

    pub fn rows_to_qt(&self) -> QList<QVariant> {
        maps(self.rows.iter().map(|row| {
            [
                ("row", QVariant::from(&row.row.repr)),
                ("first", QVariant::from(&row.first)),
                ("count", QVariant::from(&row.count)),
                ("total", QVariant::from(&row.total)),
            ]
        }))
    }
}

impl MarkView {
    fn of(shell: &Shell, place: usize, game: &ElsewhereGame) -> Option<Self> {
        let state = shell.standing_elsewhere(game);
        let transfer = shell.home_transfer(&game.id);
        (state != ElsewhereStanding::Available).then(|| Self {
            place,
            standing: standing(state),
            share: transfer.map_or(0.0, |transfer| share(transfer.received, transfer.size)),
        })
    }
}

impl GameView {
    fn of(shell: &Shell, game: &ElsewhereGame) -> Self {
        let versions: Vec<_> = (game.versions.iter())
            .map(|version| VersionView::of(shell, game, version))
            .collect();
        let sizes = versions.iter().map(|version| version.size);
        Self {
            name: game.title.clone(),
            cover: (game.cover.as_deref().and_then(|cover| cover.to_str())).map(str::to_owned),
            system: game.system.map(crate::controller::system),
            standing: standing(shell.standing_elsewhere(game)),
            holder: HolderView::of(shell.device_of(game)),
            size: sizes.reduce(f64::min).unwrap_or_default(),
            played: shell.play_elsewhere(game).map(|play| PlayView {
                console: play.console.clone(),
                last: unix_ms(play.last),
                seconds: play.time.as_secs_f64(),
            }),
            versions,
            transfer: shell
                .home_transfer(&game.id)
                .and_then(|_| TransferView::of(shell, Listed::FromHome(game.id))),
        }
    }

    pub fn to_qt(&self) -> QVariantMap {
        let versions = maps(self.versions.iter().map(|version| {
            [
                ("size", QVariant::from(&version.size)),
                ("added", QVariant::from(&version.added)),
                ("holder", QVariant::from(&version.holder.to_qt())),
                ("standing", QVariant::from(&version.standing.repr)),
            ]
        }));
        let mut game = map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("cover", QVariant::from(&url(self.cover.as_deref()))),
            (
                "platform",
                QVariant::from(&self.system.map_or(-1, |system| system.repr)),
            ),
            ("standing", QVariant::from(&self.standing.repr)),
            ("holder", QVariant::from(&self.holder.to_qt())),
            ("size", QVariant::from(&self.size)),
            ("versions", QVariant::from(&versions)),
        ]);
        if let Some(played) = &self.played {
            let console = QString::from(&played.console);
            game.insert("playedOn".into(), QVariant::from(&console));
            game.insert("lastPlayed".into(), QVariant::from(&played.last));
            game.insert("playSeconds".into(), QVariant::from(&played.seconds));
        }
        if let Some(transfer) = &self.transfer {
            game.insert("transfer".into(), QVariant::from(&transfer.to_qt()));
        }
        game
    }
}

impl HolderView {
    fn of(device: Option<&crate::home_devices::Device>) -> Self {
        device.map_or_else(Self::default, |device| Self {
            name: device.name.clone(),
            is_on: device.seen == Seen::Now,
            is_server: device.kind == DeviceKind::Server,
        })
    }

    fn to_qt(&self) -> QVariantMap {
        map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("on", QVariant::from(&self.is_on)),
            ("server", QVariant::from(&self.is_server)),
        ])
    }
}

impl VersionView {
    fn of(shell: &Shell, game: &ElsewhereGame, version: &ElsewhereVersion) -> Self {
        Self {
            size: crate::controller::bytes(version.size),
            added: unix_ms(version.added),
            holder: HolderView::of(shell.device_with(version)),
            standing: standing(shell.standing_of_version(game, version)),
        }
    }
}

impl OptionsView {
    fn of(shell: &Shell, game: Option<&GameView>) -> Self {
        let entries = shell.elsewhere_options();
        let focus = shell.elsewhere_option();
        Self {
            is_open: focus.is_some(),
            game: game.filter(|_| focus.is_some()).cloned(),
            entries: (entries.iter())
                .map(|entry| match entry {
                    ElsewhereOption::Get => ffi::ElsewhereOption::GetGame,
                    ElsewhereOption::Details => ffi::ElsewhereOption::GameElsewhereDetails,
                })
                .collect(),
            focus: optional_index(entries.iter().position(|&entry| Some(entry) == focus)),
        }
    }
}

fn row(row: ElsewhereRow) -> ffi::ElsewhereRow {
    match row {
        ElsewhereRow::Continue => ffi::ElsewhereRow::GamesToContinue,
        ElsewhereRow::NeverPlayed => ffi::ElsewhereRow::GamesNeverPlayed,
        ElsewhereRow::RecentlyAdded => ffi::ElsewhereRow::GamesRecentlyAdded,
    }
}

fn standing(standing: ElsewhereStanding) -> ffi::ElsewhereStanding {
    match standing {
        ElsewhereStanding::BeyondConsole => ffi::ElsewhereStanding::GameCannotRun,
        ElsewhereStanding::NeedsNewerHearth => ffi::ElsewhereStanding::GameTooRecent,
        ElsewhereStanding::Coming => ffi::ElsewhereStanding::GameComing,
        ElsewhereStanding::Available => ffi::ElsewhereStanding::GameAvailable,
        ElsewhereStanding::Off => ffi::ElsewhereStanding::GameOnDeviceOff,
    }
}

fn url(cover: Option<&str>) -> QUrl {
    cover.map_or_else(QUrl::default, |cover| {
        QUrl::from_local_file(&QString::from(cover))
    })
}
