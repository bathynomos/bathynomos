//! What the page of the buttons of a game has on each side of the drawing of
//! the controller (`docs/design/content.md`, "Buttons of a game").

use bathynomos_games::{PadButton, Position};
use serde::Deserialize;

/// The face buttons, from the top one round to the bottom one.
pub const FACE_BUTTONS: [Position; 4] = [
    Position::North,
    Position::West,
    Position::East,
    Position::South,
];

/// A control that the page tells about.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    /// The D-pad, whose directions stay where they are.
    Directions,
    #[serde(untagged)]
    Button(PadButton),
}

impl Control {
    pub const fn front(position: Position) -> Self {
        Self::Button(PadButton::Front(position))
    }

    pub fn is_face(self) -> bool {
        FACE_BUTTONS.map(Self::front).contains(&self)
    }
}

/// Which side of the drawing a callout is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A callout, and how many callouts and gaps between groups are above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Callout {
    pub control: Control,
    pub side: Side,
    pub row: usize,
    pub group: usize,
}

/// The controls of a controller, in groups down each side of its drawing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Callouts {
    pub left: Vec<Vec<Control>>,
    pub right: Vec<Vec<Control>>,
}

impl Callouts {
    /// Every callout, those on the left first, down each side.
    pub fn iter(&self) -> impl Iterator<Item = Callout> {
        [(Side::Left, &self.left), (Side::Right, &self.right)]
            .into_iter()
            .flat_map(|(side, groups)| {
                let controls = groups.iter().enumerate().flat_map(|(group, controls)| {
                    controls.iter().map(move |&control| (group, control))
                });
                controls
                    .enumerate()
                    .map(move |(row, (group, control))| Callout {
                        control,
                        side,
                        row,
                        group,
                    })
            })
    }

    /// The buttons, which take the focus, those on the left first.
    pub fn buttons(&self) -> impl Iterator<Item = (PadButton, Callout)> {
        self.iter().filter_map(|callout| match callout.control {
            Control::Button(button) => Some((button, callout)),
            Control::Directions => None,
        })
    }

    /// The buttons down one side.
    pub fn side(&self, side: Side) -> Vec<PadButton> {
        self.buttons()
            .filter(|(_, callout)| callout.side == side)
            .map(|(button, _)| button)
            .collect()
    }
}
