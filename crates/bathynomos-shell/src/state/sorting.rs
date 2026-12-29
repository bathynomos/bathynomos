//! The order and the filters of the library, and the panel that sets them
//! (`docs/design/content.md`, "Sort and filter").

use bathynomos_games::SystemId;

use super::{Act, Direction, Effect, ElsewhereSort, HomeView, Shell, step_in};
use crate::home_devices::DeviceId;
use crate::library::Library;
use crate::settings::LibrarySort;

/// Which games the library shows. It shows them all again once the player
/// leaves it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Filter {
    /// Only those that the current profile never played.
    pub never_played: bool,
    /// Only those of this system.
    pub platform: Option<SystemId>,
}

impl Filter {
    fn shows(self, library: &Library, game: usize) -> bool {
        let on_platform = |platform| {
            library
                .get(game)
                .is_some_and(|title| title.system == platform)
        };
        (!self.never_played || library.play(game).last_played.is_none())
            && self.platform.is_none_or(on_platform)
    }
}

/// A row of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortingRow {
    Sort(LibrarySort),
    /// An order of "All my games".
    SortElsewhere(ElsewhereSort),
    /// Asks for a part of the titles, there.
    Search,
    NeverPlayed,
    /// None for every platform. They show with games of two of them.
    Platform(Option<SystemId>),
    /// None for every device. They show there, with games on two of them.
    Device(Option<DeviceId>),
    /// Shows while a value is not its default.
    Reset,
}

impl SortingRow {
    /// The panel opens on its first row.
    pub(super) const FIRST: Self = Self::Sort(LibrarySort::ALL[0]);
}

impl Shell {
    /// The focused row of the panel; none while it is closed.
    pub fn sorting(&self) -> Option<SortingRow> {
        self.home.sorting.or_else(|| self.elsewhere_sorting())
    }

    pub fn sorting_rows(&self) -> Vec<SortingRow> {
        if self.elsewhere_is_shown() {
            return self.elsewhere_sorting_rows();
        }
        let platforms = self.platforms();
        let every = (!platforms.is_empty()).then_some(None);
        let changed = self.preferences.library_sort != LibrarySort::default() || self.is_filtered();
        LibrarySort::ALL
            .into_iter()
            .map(SortingRow::Sort)
            .chain([SortingRow::NeverPlayed])
            .chain(
                every
                    .into_iter()
                    .chain(platforms.into_iter().map(Some))
                    .map(SortingRow::Platform),
            )
            .chain(changed.then_some(SortingRow::Reset))
            .collect()
    }

    /// The platforms to choose from, in the order of their names: those of the
    /// games of the console, when there are two or more.
    fn platforms(&self) -> Vec<SystemId> {
        let held = |system: &SystemId| {
            self.library.rows().iter().any(|&game| {
                self.library
                    .get(game)
                    .is_some_and(|title| title.system == *system)
            })
        };
        let platforms: Vec<_> = self.platform_order.iter().copied().filter(held).collect();
        if platforms.len() < 2 {
            Vec::new()
        } else {
            platforms
        }
    }

    /// Whether the tab of the library can be sorted and filtered.
    pub fn sorting_offered(&self) -> bool {
        self.home.library_tab.is_sorted()
    }

    pub fn is_filtered(&self) -> bool {
        self.home.filter != Filter::default()
    }

    /// Those of `games` that the filters show.
    pub(super) fn filtered(&self, mut games: Vec<usize>) -> Vec<usize> {
        games.retain(|&game| self.home.filter.shows(&self.library, game));
        games
    }

    /// A game removed may leave no platform to choose from. The focus of the panel leaves a
    /// row that goes.
    pub(super) fn forget_gone_platform(&mut self) {
        let platforms = self.platforms();
        self.home
            .filter
            .platform
            .take_if(|platform| !platforms.contains(platform));
        let rows = self.sorting_rows();
        if let Some(focus) = &mut self.home.sorting
            && !rows.contains(focus)
        {
            *focus = if rows.contains(&SortingRow::Platform(None)) {
                SortingRow::Platform(None)
            } else {
                SortingRow::NeverPlayed
            };
        }
    }

    /// Whether the library has the input, with no layer over it.
    pub(super) fn library_in_front(&self) -> bool {
        self.screen == super::Screen::HOME
            && self.home.view == HomeView::Library
            && self.home.sorting.is_none()
            && self.who_plays.is_none()
            && !self.system_layer_open()
    }

    /// Y opens the panel over a tab that it sorts, and closes it.
    pub(super) fn toggle_sorting(&mut self) {
        if self.library_in_front() && self.home.library_tab.is_sorted() {
            self.home.sorting = Some(SortingRow::FIRST);
        } else if !self.system_layer_open() && self.screen == super::Screen::HOME {
            self.home.sorting = None;
        } else if self.add_is_in_front() && self.elsewhere_is_shown() {
            self.toggle_elsewhere_sorting();
        }
    }

    pub(super) fn act_sorting(
        &mut self,
        row: SortingRow,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        match action {
            Act::Back => {
                self.home.sorting = None;
                Vec::new()
            }
            Act::Move(direction @ (Direction::Up | Direction::Down)) => {
                match step_in(&self.sorting_rows(), Some(row), direction) {
                    Some(next) => {
                        self.home.sorting = Some(next);
                        Vec::new()
                    }
                    None => self.boundary(Some(direction), repeat),
                }
            }
            Act::Move(direction) => self.boundary(Some(direction), repeat),
            Act::Accept => self.choose_sorting(row),
        }
    }

    /// Applies at once. The focus of the library stays on its game, or goes to
    /// the first one when that game does not show any more.
    fn choose_sorting(&mut self, row: SortingRow) -> Vec<Effect> {
        let focused = self.focused_in_library();
        let sort = self.preferences.library_sort;
        match row {
            SortingRow::Sort(sort) => self.preferences.library_sort = sort,
            SortingRow::NeverPlayed => {
                self.home.filter.never_played = !self.home.filter.never_played;
            }
            SortingRow::Platform(platform) => self.home.filter.platform = platform,
            // "All my games" has them.
            SortingRow::SortElsewhere(_) | SortingRow::Search | SortingRow::Device(_) => {}
            SortingRow::Reset => {
                self.preferences.library_sort = LibrarySort::default();
                self.home.filter = Filter::default();
                self.home.sorting = self.sorting_rows().last().copied();
            }
        }
        self.home.library_focus = 0;
        self.follow_in_tab(focused);
        if self.preferences.library_sort == sort {
            Vec::new()
        } else {
            vec![Effect::StoreSettings]
        }
    }
}
