//! The page "All my games", over the page "Add": the games that the other devices of the home
//! have and this console does not (`docs/design/content.md`, "All my games").

use std::collections::BTreeSet;
use std::sync::Arc;

use bathynomos_design::sounds::Sound;
use bathynomos_design::text_entry::{Charset, Kind, Limit, Request};
use bathynomos_games::{GameId, SystemId};

use super::add::{Listed, vertical};
use super::home::step_in_grid;
use super::jump::first_of_letter;
use super::sorting::SortingRow;
use super::transfers::Speed;
use super::{Accepts, Act, Direction, Effect, NoticeKind, Shell, Subject, TextSubject};
use crate::home_devices::{
    Command, Device, DeviceId, ElsewhereGame, ElsewherePlay, ElsewhereVersion, HomeTransfer,
    HomeTransferFailure, HomeTransferState, Runs, Seen, VersionId,
};
use crate::library::{folded, initial, order_of};
use crate::settings::LibrarySort;

/// The most games in a row of "Selection", before the tile that leads to all of them.
pub const ROW_GAMES: usize = 12;

/// The longest text that the page searches for.
const MAX_SEARCH: usize = 64;

/// A tab of the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ElsewhereTab {
    /// Rows of the games to put forward.
    #[default]
    Selection,
    All,
    /// Those of a device that answers.
    Available,
}

/// A row of "Selection", which shows while it holds a game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ElsewhereRow {
    /// What the player started on another device, the last one first.
    #[default]
    Continue,
    NeverPlayed,
    RecentlyAdded,
}

/// The order of the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElsewhereSort {
    Library(LibrarySort),
    /// The last added first.
    Added,
}

/// Which games the grid shows. It shows them all again once the page closes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElsewhereFilter {
    /// In the titles.
    pub search: String,
    pub never_played: bool,
    pub platform: Option<SystemId>,
    pub device: Option<DeviceId>,
}

/// What A does with a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElsewhereStanding {
    /// This console does not run it.
    BeyondConsole,
    NeedsNewerBathynomos,
    /// It is in the list of transfers.
    Coming,
    /// A device that has it answers.
    Available,
    /// It comes once a device that has it is on.
    Off,
}

/// What A does on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElsewhereAccept {
    Game(GameId, ElsewhereStanding),
    /// The last tile of a row.
    SeeAll(ElsewhereRow),
    /// A version, in the dialog that asks for one.
    Version(VersionId, ElsewhereStanding),
    /// Opens "My devices": this console shares with no other.
    AddConsole,
}

/// What the other devices have, and what comes from them.
#[derive(Debug, Clone, Default)]
pub(super) struct Elsewhere {
    /// By their titles.
    games: Arc<[ElsewhereGame]>,
    transfers: Vec<HomeTransfer>,
    /// How fast those that copy come.
    speeds: Vec<(GameId, Speed)>,
    /// Those asked for, until the list of the transfers has them.
    asked: Vec<(GameId, VersionId)>,
    /// Whether they wait for a program in front that uses the network.
    are_held: bool,
    page: Option<Page>,
}

#[derive(Debug, Clone)]
struct Page {
    tab: ElsewhereTab,
    row: ElsewhereRow,
    /// The focus of each row of "Selection", then that of each grid, which they keep.
    row_spots: [Spot; ROWS.len()],
    grid_spots: [Spot; 2],
    /// The games of each row, by their places in the list.
    rows: [Arc<[usize]>; ROWS.len()],
    /// How many games each row leads to.
    totals: [usize; ROWS.len()],
    /// Those of the grid that shows, in its order.
    grid: Arc<[usize]>,
    sort: ElsewhereSort,
    filter: ElsewhereFilter,
    /// The focused row of the panel that sorts and filters, while it is open.
    sorting: Option<SortingRow>,
    /// Whether the page of the focused game is open over them.
    details: bool,
    /// The focused version, while the player is asked which one to bring.
    versions: Option<VersionId>,
}

/// Where a focus is: on a game, and at its place once the game goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Spot {
    game: Option<GameId>,
    place: usize,
}

/// What shows, for the sounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Scene {
    tab: ElsewhereTab,
    row: ElsewhereRow,
    focus: Option<usize>,
    sort: ElsewhereSort,
    filter: ElsewhereFilter,
    sorting: Option<SortingRow>,
    details: bool,
    versions: Option<VersionId>,
}

const ROWS: [ElsewhereRow; 3] = [
    ElsewhereRow::Continue,
    ElsewhereRow::NeverPlayed,
    ElsewhereRow::RecentlyAdded,
];

impl ElsewhereTab {
    pub const ALL: [Self; 3] = [Self::Selection, Self::All, Self::Available];
}

impl ElsewhereSort {
    /// In the order of the panel.
    const ALL: [Self; 4] = [
        Self::Library(LibrarySort::LastPlayed),
        Self::Library(LibrarySort::Name),
        Self::Library(LibrarySort::PlayTime),
        Self::Added,
    ];
    /// Most of these games were never played here, nor added.
    const DEFAULT: Self = Self::Library(LibrarySort::Name);
}

impl Page {
    fn new() -> Self {
        Self {
            tab: ElsewhereTab::default(),
            row: ElsewhereRow::default(),
            row_spots: Default::default(),
            grid_spots: Default::default(),
            rows: Default::default(),
            totals: Default::default(),
            grid: Arc::default(),
            sort: ElsewhereSort::DEFAULT,
            filter: ElsewhereFilter::default(),
            sorting: None,
            details: false,
            versions: None,
        }
    }

    /// The games of the row or of the grid that has the focus.
    fn shown(&self) -> &[usize] {
        match self.tab {
            ElsewhereTab::Selection => &self.rows[self.row as usize],
            ElsewhereTab::All | ElsewhereTab::Available => &self.grid,
        }
    }

    fn spot(&self) -> Spot {
        match self.tab {
            ElsewhereTab::Selection => self.row_spots[self.row as usize],
            ElsewhereTab::All => self.grid_spots[0],
            ElsewhereTab::Available => self.grid_spots[1],
        }
    }

    fn set_spot(&mut self, spot: Spot) {
        match self.tab {
            ElsewhereTab::Selection => self.row_spots[self.row as usize] = spot,
            ElsewhereTab::All => self.grid_spots[0] = spot,
            ElsewhereTab::Available => self.grid_spots[1] = spot,
        }
    }

    fn shown_rows(&self) -> impl DoubleEndedIterator<Item = ElsewhereRow> {
        ROWS.into_iter()
            .filter(|&row| !self.rows[row as usize].is_empty())
    }
}

impl Spot {
    /// Its place among `shown`, which has a tile past them when `ends_with_more`.
    fn resolve(
        self,
        games: &[ElsewhereGame],
        shown: &[usize],
        ends_with_more: bool,
    ) -> Option<usize> {
        let last = (shown.len() + usize::from(ends_with_more)).checked_sub(1)?;
        let on_game = self
            .game
            .and_then(|id| shown.iter().position(|&game| games[game].id == id));
        Some(on_game.unwrap_or_else(|| self.place.min(last)))
    }
}

impl ElsewhereGame {
    fn added(&self) -> Option<std::time::SystemTime> {
        self.versions.iter().map(|version| version.added).min()
    }
}

impl Scene {
    /// Whether a panel or the page of a game is over the tiles.
    pub(super) fn panel_open(&self) -> bool {
        self.sorting.is_some() || self.details
    }
}

fn runs_here(game: &ElsewhereGame) -> bool {
    game.runs == Runs::Yes
}

/// The rows that choose one of `choices`, under the one for all of them, if there are any.
fn with_all<T>(choices: Vec<T>) -> impl Iterator<Item = Option<T>> {
    let all = (!choices.is_empty()).then_some(None);
    all.into_iter().chain(choices.into_iter().map(Some))
}

impl Shell {
    /// Whether the page is open, under the list of the transfers or not.
    pub fn elsewhere_open(&self) -> bool {
        self.elsewhere.page.is_some()
    }

    pub fn elsewhere_is_shown(&self) -> bool {
        self.elsewhere_open() && !self.transfers_open()
    }

    /// Whether the tiles take the presses, with no layer over them.
    fn elsewhere_tiles_in_front(&self) -> bool {
        self.add_is_in_front()
            && self.elsewhere_is_shown()
            && self.elsewhere.page.as_ref().is_some_and(|page| {
                page.sorting.is_none() && !page.details && page.versions.is_none()
            })
    }

    /// Whether the grid of the page takes L2 and R2.
    pub(super) fn elsewhere_grid_in_front(&self) -> bool {
        self.elsewhere_tiles_in_front() && self.elsewhere_tab() != ElsewhereTab::Selection
    }

    pub fn elsewhere_games(&self) -> &Arc<[ElsewhereGame]> {
        &self.elsewhere.games
    }

    pub fn elsewhere_tab(&self) -> ElsewhereTab {
        (self.elsewhere.page.as_ref()).map_or_else(ElsewhereTab::default, |page| page.tab)
    }

    /// The rows of "Selection" that show, with the places of their games in the list.
    pub fn elsewhere_rows(&self) -> Vec<(ElsewhereRow, Arc<[usize]>)> {
        self.elsewhere.page.as_ref().map_or_else(Vec::new, |page| {
            page.shown_rows()
                .map(|row| (row, Arc::clone(&page.rows[row as usize])))
                .collect()
        })
    }

    pub fn elsewhere_row(&self) -> Option<ElsewhereRow> {
        Some(self.elsewhere.page.as_ref()?.row)
    }

    /// The focused tile of a row of "Selection".
    pub fn elsewhere_row_focus(&self, row: ElsewhereRow) -> Option<usize> {
        let page = self.elsewhere.page.as_ref()?;
        let shown = &page.rows[row as usize];
        page.row_spots[row as usize].resolve(&self.elsewhere.games, shown, true)
    }

    /// The games of the grid that shows, by their places in the list.
    pub fn elsewhere_grid(&self) -> Arc<[usize]> {
        (self.elsewhere.page.as_ref()).map_or_else(Arc::default, |page| Arc::clone(&page.grid))
    }

    /// The focused tile, in its row or in the grid.
    pub fn elsewhere_focus(&self) -> Option<usize> {
        let page = self.elsewhere.page.as_ref()?;
        let on_rows = page.tab == ElsewhereTab::Selection;
        if on_rows && page.shown().is_empty() {
            return None;
        }
        page.spot()
            .resolve(&self.elsewhere.games, page.shown(), on_rows)
    }

    /// The focused game; none on the last tile of a row.
    pub fn elsewhere_game(&self) -> Option<&ElsewhereGame> {
        let page = self.elsewhere.page.as_ref()?;
        let at = page.shown().get(self.elsewhere_focus()?)?;
        self.elsewhere.games.get(*at)
    }

    /// How many games a row leads to, past those that it shows.
    pub fn elsewhere_row_total(&self, row: ElsewhereRow) -> usize {
        let page = self.elsewhere.page.as_ref();
        page.map_or(0, |page| page.totals[row as usize])
    }

    /// Whether the grid may leave some games out.
    pub fn elsewhere_is_filtered(&self) -> bool {
        self.elsewhere_filter()
            .is_some_and(|filter| *filter != ElsewhereFilter::default())
    }

    pub fn elsewhere_filter(&self) -> Option<&ElsewhereFilter> {
        Some(&self.elsewhere.page.as_ref()?.filter)
    }

    pub fn elsewhere_sort(&self) -> Option<ElsewhereSort> {
        Some(self.elsewhere.page.as_ref()?.sort)
    }

    pub(super) fn elsewhere_sorting(&self) -> Option<SortingRow> {
        self.elsewhere.page.as_ref()?.sorting
    }

    /// Whether the page of the focused game is open.
    pub fn elsewhere_details_open(&self) -> bool {
        self.elsewhere
            .page
            .as_ref()
            .is_some_and(|page| page.details)
    }

    /// The place of the focused version, while the player is asked which one to bring.
    pub fn elsewhere_version(&self) -> Option<usize> {
        let focused = self.elsewhere.page.as_ref()?.versions?;
        let mut versions = self.elsewhere_game()?.versions.iter();
        versions.position(|version| version.id == focused)
    }

    /// What the current player did with a game of another device.
    pub fn play_elsewhere<'a>(&self, game: &'a ElsewhereGame) -> Option<&'a ElsewherePlay> {
        let player = self.profiles.current()?;
        game.plays.iter().find(|play| play.player == player)
    }

    /// The device to name for a version: one that answers, or the last one that did.
    pub fn device_with<'a>(&'a self, version: &ElsewhereVersion) -> Option<&'a Device> {
        let has_it = |device: &&Device| version.devices.contains(&device.id);
        self.home_devices()
            .devices
            .iter()
            .filter(has_it)
            .max_by_key(|device| match device.seen {
                Seen::Never => (0, None),
                Seen::At(time) => (1, Some(time)),
                Seen::Now => (2, None),
            })
    }

    /// The same for a game, whichever version it has.
    pub fn device_of<'a>(&'a self, game: &ElsewhereGame) -> Option<&'a Device> {
        let devices = game.versions.iter().filter_map(|it| self.device_with(it));
        let mut devices = devices.collect::<Vec<_>>();
        devices.sort_by_key(|device| device.seen != Seen::Now);
        devices.first().copied()
    }

    pub fn standing_elsewhere(&self, game: &ElsewhereGame) -> ElsewhereStanding {
        self.standing_of(game, None)
    }

    pub fn standing_of_version(
        &self,
        game: &ElsewhereGame,
        version: &ElsewhereVersion,
    ) -> ElsewhereStanding {
        self.standing_of(game, Some(version))
    }

    fn standing_of(
        &self,
        game: &ElsewhereGame,
        version: Option<&ElsewhereVersion>,
    ) -> ElsewhereStanding {
        let is_it = |id: GameId, of: VersionId| {
            id == game.id && version.is_none_or(|version| version.id == of)
        };
        let transfers = self.elsewhere.transfers.iter();
        let mut coming = transfers
            .map(|transfer| (transfer.game, transfer.version))
            .chain(self.elsewhere.asked.iter().copied());
        if coming.any(|(id, of)| is_it(id, of)) {
            return ElsewhereStanding::Coming;
        }
        match game.runs {
            Runs::No => return ElsewhereStanding::BeyondConsole,
            Runs::WithNewerBathynomos => return ElsewhereStanding::NeedsNewerBathynomos,
            Runs::Yes => {}
        }
        let device =
            version.map_or_else(|| self.device_of(game), |version| self.device_with(version));
        if device.is_some_and(|device| device.seen == Seen::Now) {
            ElsewhereStanding::Available
        } else {
            ElsewhereStanding::Off
        }
    }

    pub fn home_transfers(&self) -> &[HomeTransfer] {
        &self.elsewhere.transfers
    }

    pub fn home_transfer(&self, game: &GameId) -> Option<&HomeTransfer> {
        let mut transfers = self.elsewhere.transfers.iter();
        transfers.find(|transfer| transfer.game == *game)
    }

    /// The games that come wait while a program that uses the network is in front.
    pub(super) fn hold_home_transfers(&mut self, are_held: bool) -> Option<Effect> {
        let before = std::mem::replace(&mut self.elsewhere.are_held, are_held);
        (before != are_held).then_some(Effect::HomeDevices(Command::HoldGames(are_held)))
    }

    fn follow_home_speed(&mut self) {
        let now = self.now_ms;
        let mut known = std::mem::take(&mut self.elsewhere.speeds);
        let transfers = self.elsewhere.transfers.iter();
        let copying = transfers.filter(|transfer| transfer.state == HomeTransferState::Copying);
        let speeds = copying.map(|transfer| {
            let at = known.iter().position(|(game, _)| *game == transfer.game);
            let mut speed = at.map_or_else(
                || Speed::new(now, transfer.received),
                |at| known.swap_remove(at).1,
            );
            speed.follow(now, transfer.received);
            (transfer.game, speed)
        });
        self.elsewhere.speeds = speeds.collect();
    }

    /// How fast a game that copies comes.
    pub fn home_transfer_speed(&self, game: &GameId) -> Option<&Speed> {
        let mut speeds = self.elsewhere.speeds.iter();
        let (_, speed) = speeds.find(|(copying, _)| copying == game)?;
        Some(speed)
    }

    /// The seconds that it still takes; none until its speed is steady.
    pub fn home_transfer_remaining(&self, transfer: &HomeTransfer) -> Option<u64> {
        let left = transfer.size.saturating_sub(transfer.received);
        (self.home_transfer_speed(&transfer.game)?).remaining_seconds(left)
    }

    /// When to tell that nothing of one of them comes any more.
    pub(super) fn late_home_transfer_ms(&self) -> Option<u64> {
        let speeds = self.elsewhere.speeds.iter();
        speeds.filter_map(|(_, speed)| speed.late_ms()).min()
    }

    pub(super) fn follow_late_home_transfers(&mut self) {
        for (game, speed) in &mut self.elsewhere.speeds {
            let mut transfers = self.elsewhere.transfers.iter();
            let transfer = transfers.find(|transfer| transfer.game == *game);
            let received = transfer.map_or(0, |transfer| transfer.received);
            speed.follow_late(self.now_ms, received);
        }
    }

    pub(super) fn elsewhere_scene(&self) -> Option<Scene> {
        let page = self.elsewhere.page.as_ref()?;
        Some(Scene {
            tab: page.tab,
            row: page.row,
            focus: self.elsewhere_focus(),
            sort: page.sort,
            filter: page.filter.clone(),
            sorting: page.sorting,
            details: page.details,
            versions: page.versions,
        })
    }

    pub(super) fn open_elsewhere(&mut self) -> Vec<Effect> {
        self.elsewhere.page = Some(Page::new());
        self.settle_elsewhere();
        self.read_covers()
    }

    /// Whether something is open over its tiles.
    pub(super) fn elsewhere_layer_open(&self) -> bool {
        (self.elsewhere_scene()).is_some_and(|page| page.panel_open() || page.versions.is_some())
    }

    /// The panel and the dialog close; the page of a game stays.
    pub(super) fn close_elsewhere_layers(&mut self) {
        if let Some(page) = &mut self.elsewhere.page {
            page.sorting = None;
            page.versions = None;
        }
    }

    pub(super) fn close_elsewhere(&mut self) {
        self.elsewhere.page = None;
    }

    /// The first row shows its covers large.
    fn read_covers(&self) -> Vec<Effect> {
        let first = self.elsewhere_rows().into_iter().next();
        let Some((_, games)) = first else {
            return Vec::new();
        };
        let ids = games.iter().map(|&game| self.elsewhere.games[game].id);
        vec![Effect::HomeDevices(Command::ReadCovers(ids.collect()))]
    }

    pub(super) fn elsewhere_reported(&mut self, games: &Arc<[ElsewhereGame]>) {
        let mut sorted = games.to_vec();
        sorted.retain(|game| !game.versions.is_empty());
        sorted.sort_by_cached_key(|game| order_of(&game.title, game.id));
        self.elsewhere.games = sorted.into();
        self.elsewhere
            .asked
            .retain(|(id, _)| self.elsewhere.games.iter().any(|game| game.id == *id));
        self.settle_elsewhere();
        self.follow_add_rows();
    }

    pub(super) fn home_transfers_reported(&mut self, transfers: Vec<HomeTransfer>) {
        let entries = self.listed_if_open();
        let before = std::mem::replace(&mut self.elsewhere.transfers, transfers);
        self.follow_home_speed();
        let listed = self.elsewhere.transfers.iter();
        let listed: BTreeSet<_> = listed.map(|it| (it.game, it.version)).collect();
        self.elsewhere.asked.retain(|asked| !listed.contains(asked));
        let failed: Vec<_> = (self.elsewhere.transfers.iter())
            .filter(|now| {
                // One that is gone may only be on its way to another drive: the list tells it.
                matches!(now.state, HomeTransferState::Failed(why) if why != HomeTransferFailure::Gone)
                    && !before
                        .iter()
                        .any(|it| it.game == now.game && it.state == now.state)
            })
            .map(|transfer| transfer.title.clone())
            .collect();
        // The list tells it.
        if !(self.add_open() && self.transfers_open()) {
            for title in failed {
                self.notify(NoticeKind::TransferFailed(title), Subject::HomeDevices);
            }
        }
        self.follow_list(&entries);
    }

    /// What was asked for could not be: A asks again.
    pub(super) fn forget_asked_games(&mut self) {
        self.elsewhere.asked.clear();
    }

    /// The games of the rows and of the grid, after a change of what they come from.
    pub(super) fn settle_elsewhere(&mut self) {
        let (devices, platforms) = (self.devices_listed(), self.platforms_listed());
        let Some(page) = &mut self.elsewhere.page else {
            return;
        };
        let filter = &mut page.filter;
        filter.device.take_if(|device| !devices.contains(device));
        filter
            .platform
            .take_if(|platform| !platforms.contains(platform));
        let mut rows = ROWS.map(|row| self.games_of_row(row));
        let totals = rows.each_ref().map(Vec::len);
        for row in &mut rows {
            row.truncate(ROW_GAMES);
        }
        let page = self.elsewhere.page.as_ref();
        let grid = page.map_or_else(Vec::new, |page| self.games_of_grid(page));
        if let Some(page) = &mut self.elsewhere.page {
            page.rows = rows.map(Into::into);
            page.totals = totals;
            page.grid = grid.into();
            let first = page.shown_rows().next();
            if page.rows[page.row as usize].is_empty()
                && let Some(first) = first
            {
                page.row = first;
            }
        }
        // What was opened over a game closes with it, and the dialog once its version goes or
        // is the only one left.
        let game = self.elsewhere_game();
        let shown = game.map(|game| game.id);
        let is_to_choose =
            game.is_some_and(|game| game.versions.len() > 1) && self.elsewhere_version().is_some();
        if let Some(page) = &mut self.elsewhere.page {
            let is_same = shown.is_some() && page.spot().game == shown;
            page.details &= is_same;
            page.versions.take_if(|_| !(is_same && is_to_choose));
        }
    }

    /// The focus holds on to its game, over which something opens.
    fn hold_elsewhere(&mut self) {
        if let Some(place) = self.elsewhere_focus() {
            self.focus_elsewhere(place);
        }
    }

    fn games_of_row(&self, row: ElsewhereRow) -> Vec<usize> {
        let games = &self.elsewhere.games;
        let mut shown: Vec<_> = (0..games.len())
            .filter(|&game| match row {
                ElsewhereRow::Continue => self.play_elsewhere(&games[game]).is_some(),
                ElsewhereRow::NeverPlayed => self.play_elsewhere(&games[game]).is_none(),
                ElsewhereRow::RecentlyAdded => true,
            })
            .collect();
        match row {
            ElsewhereRow::Continue => {
                self.sort_elsewhere(&mut shown, ElsewhereSort::Library(LibrarySort::LastPlayed));
            }
            ElsewhereRow::NeverPlayed => {}
            ElsewhereRow::RecentlyAdded => self.sort_elsewhere(&mut shown, ElsewhereSort::Added),
        }
        shown
    }

    fn games_of_grid(&self, page: &Page) -> Vec<usize> {
        let search = folded(&page.filter.search);
        let games = &self.elsewhere.games;
        let mut shown: Vec<_> = (0..games.len())
            .filter(|&at| {
                let game = &games[at];
                (page.tab != ElsewhereTab::Available
                    || (self.device_of(game)).is_some_and(|device| device.seen == Seen::Now))
                    && (!page.filter.never_played || self.play_elsewhere(game).is_none())
                    && (page.filter.platform).is_none_or(|system| game.system == Some(system))
                    && page.filter.device.is_none_or(|device| {
                        let mut versions = game.versions.iter();
                        versions.any(|version| version.devices.contains(&device))
                    })
                    && (search.is_empty() || folded(&game.title).contains(&search))
            })
            .collect();
        self.sort_elsewhere(&mut shown, page.sort);
        shown
    }

    /// Those that are the same for `sort` stay in the order of their titles.
    fn sort_elsewhere(&self, shown: &mut [usize], sort: ElsewhereSort) {
        let games = &self.elsewhere.games;
        let play = |game: usize| self.play_elsewhere(&games[game]);
        match sort {
            ElsewhereSort::Library(LibrarySort::Name) => {}
            ElsewhereSort::Library(LibrarySort::LastPlayed) => {
                shown.sort_by_key(|&game| std::cmp::Reverse(play(game).map(|play| play.last)));
            }
            ElsewhereSort::Library(LibrarySort::PlayTime) => {
                shown.sort_by_key(|&game| std::cmp::Reverse(play(game).map(|play| play.time)));
            }
            ElsewhereSort::Added => {
                shown.sort_by_key(|&game| std::cmp::Reverse(games[game].added()));
            }
        }
    }

    /// The devices to choose from: those that have one of the games, when there are two or
    /// more.
    fn devices_listed(&self) -> Vec<DeviceId> {
        let games = self.elsewhere.games.iter();
        let versions = games.flat_map(|game| &game.versions);
        let listed: BTreeSet<_> = versions.flat_map(|it| &it.devices).collect();
        let devices = self.home_devices().devices.iter();
        let devices: Vec<_> = devices
            .map(|device| device.id)
            .filter(|id| listed.contains(id))
            .collect();
        if devices.len() < 2 {
            Vec::new()
        } else {
            devices
        }
    }

    /// The platforms to choose from, in the order of their names, when there are two or more.
    fn platforms_listed(&self) -> Vec<SystemId> {
        let games = self.elsewhere.games.iter();
        let held: Vec<_> = games.filter_map(|game| game.system).collect();
        let platforms: Vec<_> = (self.platform_order.iter().copied())
            .filter(|system| held.contains(system))
            .collect();
        if platforms.len() < 2 {
            Vec::new()
        } else {
            platforms
        }
    }

    /// The rows of the panel that sorts and filters the page.
    pub(super) fn elsewhere_sorting_rows(&self) -> Vec<SortingRow> {
        let changed = (self.elsewhere.page.as_ref()).is_some_and(|page| {
            page.sort != ElsewhereSort::DEFAULT || page.filter != ElsewhereFilter::default()
        });
        [SortingRow::Search]
            .into_iter()
            .chain(
                ElsewhereSort::ALL
                    .into_iter()
                    .map(SortingRow::SortElsewhere),
            )
            .chain([SortingRow::NeverPlayed])
            .chain(with_all(self.devices_listed()).map(SortingRow::Device))
            .chain(with_all(self.platforms_listed()).map(SortingRow::Platform))
            .chain(changed.then_some(SortingRow::Reset))
            .collect()
    }

    pub(super) fn elsewhere_accept(&self) -> Accepts {
        let Some(page) = &self.elsewhere.page else {
            return Accepts::Nothing;
        };
        if let Some(row) = page.sorting {
            return Accepts::Sorting(row);
        }
        let Some(game) = self.elsewhere_game() else {
            return if self.shares_with_none() {
                Accepts::Elsewhere(ElsewhereAccept::AddConsole)
            } else if self.elsewhere_focus().is_some() {
                Accepts::Elsewhere(ElsewhereAccept::SeeAll(page.row))
            } else {
                Accepts::Nothing
            };
        };
        let version = (self.elsewhere_version()).and_then(|at| game.versions.get(at));
        let accept = match version {
            Some(version) => {
                ElsewhereAccept::Version(version.id, self.standing_of_version(game, version))
            }
            None if page.details && !runs_here(game) => return Accepts::Nothing,
            None => ElsewhereAccept::Game(game.id, self.standing_elsewhere(game)),
        };
        Accepts::Elsewhere(accept)
    }

    /// Whether there is no other device whose games could show.
    pub fn shares_with_none(&self) -> bool {
        self.home_devices().devices.is_empty()
    }

    pub(super) fn act_elsewhere(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        let Some(page) = &self.elsewhere.page else {
            return Vec::new();
        };
        let (sorting, details) = (page.sorting, page.details);
        if let Some(row) = sorting {
            return self.act_elsewhere_sorting(row, action, repeat);
        }
        if let Some(version) = self.elsewhere_version() {
            return self.act_elsewhere_versions(version, action, repeat);
        }
        if details {
            return self.act_elsewhere_details(action, repeat);
        }
        match (action, self.elsewhere_accept()) {
            (Act::Back, _) => {
                self.close_elsewhere();
                Vec::new()
            }
            (Act::Accept, Accepts::Elsewhere(ElsewhereAccept::Game(..))) => self.get_elsewhere(),
            (Act::Accept, Accepts::Elsewhere(ElsewhereAccept::SeeAll(row))) => {
                self.see_all(row);
                Vec::new()
            }
            (Act::Accept, Accepts::Elsewhere(ElsewhereAccept::AddConsole)) => {
                self.show_my_devices();
                Vec::new()
            }
            (Act::Accept, _) => Vec::new(),
            (Act::Move(direction), _) => {
                if self.move_elsewhere(direction) {
                    Vec::new()
                } else {
                    self.boundary(Some(direction), repeat)
                }
            }
        }
    }

    /// False at an edge.
    fn move_elsewhere(&mut self, direction: Direction) -> bool {
        let Some(focus) = self.elsewhere_focus() else {
            return false;
        };
        let columns = self.home.columns.max(1);
        let Some(page) = &mut self.elsewhere.page else {
            return false;
        };
        if page.tab == ElsewhereTab::Selection {
            let to = match direction {
                Direction::Left => focus.checked_sub(1),
                Direction::Right => Some(focus + 1).filter(|&to| to <= page.shown().len()),
                Direction::Up | Direction::Down => {
                    let rows: Vec<_> = page.shown_rows().collect();
                    return match vertical(&rows, page.row, direction) {
                        Some(row) => {
                            page.row = row;
                            true
                        }
                        None => false,
                    };
                }
            };
            return to.is_some_and(|to| {
                self.focus_elsewhere(to);
                true
            });
        }
        let next = step_in_grid(focus, page.grid.len(), columns, direction);
        next.is_some_and(|to| {
            self.focus_elsewhere(to);
            true
        })
    }

    fn focus_elsewhere(&mut self, place: usize) {
        let games = &self.elsewhere.games;
        if let Some(page) = &mut self.elsewhere.page {
            let game = page.shown().get(place).map(|&game| games[game].id);
            page.set_spot(Spot { game, place });
        }
    }

    /// Brings the focused game, or shows how far it is. The player picks from several
    /// versions, and the page of a game that cannot come tells why.
    fn get_elsewhere(&mut self) -> Vec<Effect> {
        let Some(game) = self.elsewhere_game() else {
            return Vec::new();
        };
        let is_asked = game.versions.len() > 1;
        match self.standing_elsewhere(game) {
            ElsewhereStanding::BeyondConsole | ElsewhereStanding::NeedsNewerBathynomos => {
                self.set_elsewhere_details(true);
                Vec::new()
            }
            ElsewhereStanding::Available | ElsewhereStanding::Off if is_asked => {
                self.set_elsewhere_version(Some(0));
                Vec::new()
            }
            ElsewhereStanding::Available | ElsewhereStanding::Off | ElsewhereStanding::Coming => {
                self.get_version(0)
            }
        }
    }

    fn get_version(&mut self, place: usize) -> Vec<Effect> {
        let Some(game) = self.elsewhere_game() else {
            return Vec::new();
        };
        let Some(version) = game.versions.get(place) else {
            return Vec::new();
        };
        let (id, version_id) = (game.id, version.id);
        // Another version may be on its way.
        match self.standing_elsewhere(game) {
            ElsewhereStanding::Coming => {
                if self.home_transfer(&id).is_some() {
                    self.show_listed(Listed::FromHome(id));
                }
                Vec::new()
            }
            ElsewhereStanding::BeyondConsole | ElsewhereStanding::NeedsNewerBathynomos => {
                Vec::new()
            }
            ElsewhereStanding::Available | ElsewhereStanding::Off => {
                self.elsewhere.asked.push((id, version_id));
                vec![Effect::HomeDevices(Command::Fetch(id, version_id))]
            }
        }
    }

    /// The grid shows all the games of a row, in its order.
    fn see_all(&mut self, row: ElsewhereRow) {
        if let Some(page) = &mut self.elsewhere.page {
            page.tab = ElsewhereTab::All;
            page.grid_spots = Default::default();
            page.filter = ElsewhereFilter {
                never_played: row == ElsewhereRow::NeverPlayed,
                ..ElsewhereFilter::default()
            };
            page.sort = match row {
                ElsewhereRow::Continue => ElsewhereSort::Library(LibrarySort::LastPlayed),
                ElsewhereRow::NeverPlayed => ElsewhereSort::DEFAULT,
                ElsewhereRow::RecentlyAdded => ElsewhereSort::Added,
            };
        }
        self.settle_elsewhere();
        self.stop_repeat();
    }

    /// L1 and R1.
    pub(super) fn change_elsewhere_tab(&mut self, direction: Direction) -> Vec<Effect> {
        let shown = self.elsewhere_tab();
        let to = match direction {
            Direction::Left => (shown as usize).checked_sub(1),
            _ => Some(shown as usize + 1),
        };
        let to = to.and_then(|at| ElsewhereTab::ALL.get(at));
        let Some(&to) = to.filter(|_| !self.elsewhere.games.is_empty()) else {
            self.sound = Some(Sound::Boundary);
            return self.boundary(Some(direction), false);
        };
        if let Some(page) = &mut self.elsewhere.page {
            page.tab = to;
        }
        self.settle_elsewhere();
        self.stop_repeat();
        self.sound = self.move_sound(false);
        Vec::new()
    }

    pub(super) fn elsewhere_takes_tabs(&self) -> bool {
        self.elsewhere_tiles_in_front()
    }

    /// L2 and R2, in the grid: the next letter by name, and otherwise a page. Whether the focus
    /// moved, and the letter that it reached.
    pub(super) fn jump_elsewhere(&mut self, forward: bool) -> (bool, Option<String>) {
        let (Some(focus), Some(page)) = (self.elsewhere_focus(), &self.elsewhere.page) else {
            return (false, None);
        };
        let (place, letter) = if page.sort == ElsewhereSort::DEFAULT {
            let games = page.grid.iter();
            let letters = games.map(|&game| initial(&self.elsewhere.games[game].title));
            first_of_letter(letters, focus, forward).unzip()
        } else {
            (self.home.page_from(focus, forward, page.grid.len()), None)
        };
        if let Some(place) = place {
            self.focus_elsewhere(place);
        }
        (place.is_some(), letter)
    }

    /// Y opens the panel over a grid, and closes it.
    pub(super) fn toggle_elsewhere_sorting(&mut self) {
        let opens = self.elsewhere_grid_in_front() && !self.elsewhere.games.is_empty();
        if let Some(page) = &mut self.elsewhere.page {
            page.sorting = opens.then_some(SortingRow::Search);
        }
    }

    fn act_elsewhere_sorting(&mut self, row: SortingRow, action: Act, repeat: bool) -> Vec<Effect> {
        let next = match action {
            Act::Back => None,
            Act::Move(direction) => {
                match vertical(&self.elsewhere_sorting_rows(), row, direction) {
                    Some(next) => Some(next),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            Act::Accept => {
                self.choose_elsewhere_sorting(row);
                return Vec::new();
            }
        };
        if let Some(page) = &mut self.elsewhere.page {
            page.sorting = next;
        }
        Vec::new()
    }

    /// Applies at once. The focus stays on its game, or goes to the first one when that game
    /// does not show any more.
    fn choose_elsewhere_sorting(&mut self, row: SortingRow) {
        self.hold_elsewhere();
        let Some(page) = &mut self.elsewhere.page else {
            return;
        };
        match row {
            SortingRow::Search => {
                let search = page.filter.search.clone();
                return self.ask_search(search);
            }
            SortingRow::SortElsewhere(sort) => page.sort = sort,
            SortingRow::NeverPlayed => page.filter.never_played = !page.filter.never_played,
            SortingRow::Device(device) => page.filter.device = device,
            SortingRow::Platform(platform) => page.filter.platform = platform,
            SortingRow::Reset => {
                page.sort = ElsewhereSort::DEFAULT;
                page.filter = ElsewhereFilter::default();
            }
            // It sorts the library.
            SortingRow::Sort(_) => {}
        }
        self.follow_filter();
        if row == SortingRow::Reset {
            let last = self.elsewhere_sorting_rows().last().copied();
            if let Some(page) = &mut self.elsewhere.page {
                page.sorting = last;
            }
        }
    }

    fn follow_filter(&mut self) {
        for spot in (self.elsewhere.page.iter_mut()).flat_map(|page| &mut page.grid_spots) {
            spot.place = 0;
        }
        self.settle_elsewhere();
        // The game keeps the focus from its new place.
        self.hold_elsewhere();
    }

    fn ask_search(&mut self, text: String) {
        let request = Request {
            text,
            kind: Kind::Name,
            min_chars: 0,
            max: Limit::Chars(MAX_SEARCH),
            charset: Charset::Any,
        };
        self.ask_text(TextSubject::GameSearch, request, |shell, text| {
            if let (Some(text), Some(page)) = (text, &mut shell.elsewhere.page) {
                page.filter.search = text.trim().to_owned();
                shell.follow_filter();
            }
            Vec::new()
        });
    }

    /// ≡ opens the page of the focused game, and closes it.
    pub(super) fn toggle_elsewhere_details(&mut self) {
        let opens = self.elsewhere_tiles_in_front() && self.elsewhere_game().is_some();
        if self.elsewhere_version().is_none() {
            self.set_elsewhere_details(opens);
        }
    }

    fn set_elsewhere_details(&mut self, shown: bool) {
        self.hold_elsewhere();
        if let Some(page) = &mut self.elsewhere.page {
            page.details = shown;
        }
        self.stop_repeat();
    }

    fn set_elsewhere_version(&mut self, focus: Option<usize>) {
        self.hold_elsewhere();
        let game = self.elsewhere_game();
        let version = game.and_then(|game| Some(game.versions.get(focus?)?.id));
        if let Some(page) = &mut self.elsewhere.page {
            page.versions = version;
        }
    }

    fn act_elsewhere_details(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        match action {
            Act::Back => {
                self.set_elsewhere_details(false);
                Vec::new()
            }
            Act::Accept if self.elsewhere_game().is_some_and(runs_here) => self.get_elsewhere(),
            Act::Accept => Vec::new(),
            Act::Move(direction) => self.boundary(Some(direction), repeat),
        }
    }

    fn act_elsewhere_versions(&mut self, focus: usize, action: Act, repeat: bool) -> Vec<Effect> {
        let versions = self.elsewhere_game().map_or(0, |game| game.versions.len());
        match action {
            Act::Back => {
                self.set_elsewhere_version(None);
                Vec::new()
            }
            Act::Accept => {
                self.set_elsewhere_version(None);
                self.get_version(focus)
            }
            Act::Move(direction) => {
                let places: Vec<_> = (0..versions).collect();
                match vertical(&places, focus, direction) {
                    Some(next) => {
                        self.set_elsewhere_version(Some(next));
                        Vec::new()
                    }
                    None => self.boundary(Some(direction), repeat),
                }
            }
        }
    }

    /// The player gives up a game that comes, or tries again one that failed.
    pub(super) fn stop_home_transfer(&mut self, game: GameId) -> Vec<Effect> {
        let entries = self.listed();
        let mut transfers = self.elsewhere.transfers.iter();
        let Some(at) = transfers.position(|it| it.game == game) else {
            return Vec::new();
        };
        let gone = self.elsewhere.transfers.remove(at);
        self.follow_home_speed();
        self.follow_list(&entries);
        let command = Command::StopFetching(gone.game, gone.version);
        vec![Effect::HomeDevices(command)]
    }

    pub(super) fn retry_home_transfer(&mut self, game: GameId) -> Vec<Effect> {
        let mut transfers = self.elsewhere.transfers.iter_mut();
        let Some(transfer) = transfers.find(|transfer| transfer.game == game) else {
            return Vec::new();
        };
        transfer.state = HomeTransferState::Queued;
        let command = Command::Fetch(transfer.game, transfer.version);
        vec![Effect::HomeDevices(command)]
    }
}
