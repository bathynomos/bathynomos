//! The options panel of a game, and the pages it opens
//! (`docs/design/content.md`, "Game options", "Game details" and "Buttons of
//! a game").

use bathynomos_games::{ButtonMarks, GameButton, PadButton};
use bathynomos_library::Place;

use super::{Direction, step_in};
use crate::callouts::{Callouts, Side};

/// An entry of the panel, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GameOption {
    /// Resumes the game when it is the suspended one. Shows for a game that the console runs.
    Play,
    /// Shows for a game while the library shows.
    Favourite,
    /// Shows on a wide screen.
    Details,
    /// Shows for a game whose engine places the buttons of its console.
    Buttons,
    /// Copies the game to this place, then takes it away from its own. Shows for each other
    /// place that is connected, while the game has no unit.
    Move(Place),
    /// Shows while the game is the suspended one.
    Close,
    /// Shows while the game has no unit.
    Remove,
}

/// What the entries that do not always show depend on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GameConditions {
    pub(super) suspended: bool,
    /// The machine runs its system.
    pub(super) runs: bool,
    pub(super) removable: bool,
    pub(super) markable: bool,
    pub(super) has_buttons: bool,
    pub(super) moves_to: Vec<Place>,
    /// The details have a page of their own: on a narrow screen, the options are
    /// on the page that tells them.
    pub(super) details_apart: bool,
}

/// A page over the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamePage {
    Details,
    Buttons(ButtonsPage),
}

/// The page of the buttons of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ButtonsPage {
    pub focus: ButtonsFocus,
    /// The list over the page, while the player chooses what the focused
    /// button does.
    pub choice: Option<ButtonChoice>,
}

/// The buttons of the game's console, to choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ButtonChoice {
    /// None for nothing, which a button on the back can do.
    pub focus: Option<GameButton>,
    /// The marks of the controller that opened the list, which the places on
    /// screen are for: the choice may come from another one.
    pub marks: ButtonMarks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonsFocus {
    /// Left and right change it.
    Layout,
    /// A button of the player's controller: A lists what it can do.
    Button(PadButton),
}

impl ButtonsFocus {
    /// The next one in `direction` among `callouts`; none at an edge. The
    /// layout is above both sides, and leads to the left one if it has buttons.
    pub(super) fn step(self, direction: Direction, callouts: &Callouts) -> Option<Self> {
        let (left, right) = (callouts.side(Side::Left), callouts.side(Side::Right));
        let Self::Button(button) = self else {
            let first = left.first().or(right.first());
            let first = first.filter(|_| direction == Direction::Down);
            return first.copied().map(Self::Button);
        };
        let row = |side: &[PadButton]| side.iter().position(|&it| it == button);
        let (side, other, across, row) = match row(&left) {
            Some(row) => (&left, &right, Direction::Right, row),
            None => (&right, &left, Direction::Left, row(&right)?),
        };
        match direction {
            Direction::Up if row == 0 => Some(Self::Layout),
            Direction::Up | Direction::Down => {
                step_in(side, Some(button), direction).map(Self::Button)
            }
            _ if direction == across => other.get(row).or(other.last()).copied().map(Self::Button),
            _ => None,
        }
    }
}

impl ButtonsPage {
    pub(super) const OPENED: Self = Self {
        focus: ButtonsFocus::Layout,
        choice: None,
    };
}

/// The panel of `game`, from its opening until it closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Options {
    pub game: usize,
    pub focus: GameOption,
    pub page: Option<GamePage>,
}

impl Options {
    pub(super) fn new(game: usize, conditions: &GameConditions) -> Self {
        Self {
            game,
            focus: Self::entries(conditions)
                .first()
                .copied()
                .unwrap_or(GameOption::Details),
            page: None,
        }
    }

    pub(super) fn entries(conditions: &GameConditions) -> Vec<GameOption> {
        let moves = conditions
            .moves_to
            .iter()
            .map(|&place| (GameOption::Move(place), true));
        let first = [
            (GameOption::Play, conditions.runs || conditions.suspended),
            (GameOption::Favourite, conditions.markable),
            (GameOption::Details, conditions.details_apart),
            (GameOption::Buttons, conditions.has_buttons),
        ];
        let last = [
            (GameOption::Close, conditions.suspended),
            (GameOption::Remove, conditions.removable),
        ];
        (first.into_iter().chain(moves).chain(last))
            .filter_map(|(entry, shows)| shows.then_some(entry))
            .collect()
    }

    /// Moves to the entry before or after; false at an end.
    pub(super) fn move_focus(&mut self, direction: Direction, conditions: &GameConditions) -> bool {
        step_in(&Self::entries(conditions), Some(self.focus), direction)
            .inspect(|&entry| self.focus = entry)
            .is_some()
    }

    /// Focus leaves an entry that went for Game details, or else for the first
    /// one, and not for Remove game, which may have come in its place.
    pub(super) fn settle(&mut self, conditions: &GameConditions) {
        let entries = Self::entries(conditions);
        if !conditions.details_apart && self.page == Some(GamePage::Details) {
            self.page = None;
        }
        if !entries.contains(&self.focus) {
            self.focus = if entries.contains(&GameOption::Details) {
                GameOption::Details
            } else {
                entries.first().copied().unwrap_or(self.focus)
            };
        }
    }

    pub fn buttons_page(&self) -> Option<ButtonsPage> {
        match self.page {
            Some(GamePage::Buttons(page)) => Some(page),
            _ => None,
        }
    }

    /// The list of what a button does is closed.
    pub(super) fn without_choice(mut self) -> Self {
        if let Some(GamePage::Buttons(page)) = &mut self.page {
            page.choice = None;
        }
        self
    }
}
