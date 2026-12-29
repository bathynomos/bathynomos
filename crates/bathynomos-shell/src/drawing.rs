//! The drawings of controllers on the page of the buttons of a game: those of
//! the vendored files of `assets/vector-gamepads/`, and those that the sheets
//! of machines describe (`crate::sheet`).
//!
//! A drawing is split into shapes, so that the view can light one button. The
//! files have flat colours; each stands for a part of the controller, which
//! the view paints with the tokens of the interface.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bathynomos_games::{ButtonMarks, PadButton, Position};

use crate::callouts::{Callouts, Control, FACE_BUTTONS};

/// What a shape stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Nothing,
    /// The buttons, and what is set back in the body.
    Well,
    /// The top of a stick or a shoulder.
    Cap,
    Body,
    /// The edges of the body.
    Edge,
    /// The outline of a button.
    Outline,
    /// The sign on a button.
    Sign,
}

impl Tone {
    fn of_fill(colour: Option<&str>) -> Self {
        match colour {
            None | Some("none") => Self::Nothing,
            Some("black") => Self::Well,
            Some("#1A1A1A") => Self::Cap,
            Some("#333333" | "#4D4D4D" | "#666666") => Self::Body,
            Some(_) => Self::Sign,
        }
    }

    fn of_stroke(colour: Option<&str>) -> Self {
        match colour {
            None => Self::Nothing,
            Some("black") => Self::Edge,
            Some("white") => Self::Outline,
            Some(_) => Self::Sign,
        }
    }
}

/// One shape of a drawing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shape {
    /// The button it is part of, if any.
    pub button: Option<PadButton>,
    /// SVG path data.
    pub path: String,
    pub fill: Tone,
    pub stroke: Tone,
}

/// A point of a drawing.
pub type Point = (i32, i32);

/// Where the line of a control ends on a drawing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Line {
    pub control: Control,
    pub end: Point,
    /// Where it leaves the level, when it does not go beside the drawing.
    pub turn: Option<i32>,
}

/// The circle around the face buttons, which share a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Face {
    pub centre: Point,
    pub radius: i32,
    pub line_end: Point,
}

/// A controller, in units of its own.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Drawing {
    /// From the back to the front.
    pub shapes: Vec<Shape>,
    /// The top left and the bottom right of what is drawn.
    pub bounds: (Point, Point),
    /// Those of every control but the face buttons.
    pub lines: Vec<Line>,
    pub face: Face,
    pub callouts: Callouts,
    /// What is printed on the buttons whose marks do not tell it.
    pub printed: BTreeMap<PadButton, Printed>,
}

/// What is printed on a button.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Printed {
    /// A glyph, by its name.
    Glyph(String),
    Word(String),
}

/// A vendored drawing, in the units of its file.
struct File {
    svg: &'static str,
    /// The shapes of each button, by their order in the file.
    buttons: [(Position, &'static [usize]); Position::ALL.len()],
    /// The shapes not drawn: the background, and details too small to read.
    left_out: &'static [usize],
    bounds: (Point, Point),
    /// Where the line of each button that has one of its own ends.
    anchors: [(Position, Point); 8],
    /// Where the lines of the select and the start buttons, which come from
    /// above, turn down.
    turns: (i32, i32),
    directions: Point,
    face: Face,
}

static XBOX: File = File {
    svg: include_str!("../assets/vector-gamepads/xbox-one.svg"),
    buttons: [
        (Position::South, &[16, 17]),
        (Position::East, &[18, 19]),
        (Position::North, &[20, 21]),
        (Position::West, &[22, 23]),
        (Position::L1, &[3]),
        (Position::R1, &[1]),
        (Position::L2, &[4]),
        (Position::R2, &[2]),
        (Position::L3, &[9, 10]),
        (Position::R3, &[7, 8]),
        (Position::Select, &[12, 13]),
        (Position::Start, &[14, 15]),
    ],
    left_out: &[0],
    bounds: ((301, 536), (1754, 1624)),
    anchors: [
        (Position::L1, (517, 632)),
        (Position::R1, (1538, 632)),
        (Position::L2, (548, 572)),
        (Position::R2, (1507, 572)),
        (Position::L3, (548, 858)),
        (Position::R3, (1316, 1125)),
        (Position::Select, (923, 798)),
        (Position::Start, (1137, 800)),
    ],
    turns: (833, 1227),
    directions: (724, 1114),
    face: Face {
        centre: (1408, 839),
        radius: 168,
        line_end: (1571, 880),
    },
};

static PLAYSTATION: File = File {
    svg: include_str!("../assets/vector-gamepads/dualshock-4.svg"),
    buttons: [
        (Position::South, &[30, 31]),
        (Position::East, &[32, 33]),
        (Position::North, &[26, 27]),
        (Position::West, &[28, 29]),
        (Position::L1, &[10]),
        (Position::R1, &[5]),
        (Position::L2, &[11]),
        (Position::R2, &[6]),
        (Position::L3, &[8, 9]),
        (Position::R3, &[3, 4]),
        (Position::Select, &[43]),
        (Position::Start, &[35]),
    ],
    left_out: &[
        0, 21, 23, 24, 36, 37, 38, 39, 40, 41, 42, 44, 45, 46, 47, 48,
    ],
    bounds: ((185, 496), (1863, 1552)),
    anchors: [
        (Position::L1, (411, 585)),
        (Position::R1, (1637, 585)),
        (Position::L2, (420, 553)),
        (Position::R2, (1628, 553)),
        (Position::L3, (647, 1138)),
        (Position::R3, (1401, 1138)),
        (Position::Select, (688, 695)),
        (Position::Start, (1361, 695)),
    ],
    turns: (644, 1405),
    directions: (328, 904),
    face: Face {
        centre: (1554, 904),
        radius: 199,
        line_end: (1750, 940),
    },
};

static NINTENDO: File = File {
    svg: include_str!("../assets/vector-gamepads/switch-joycon.svg"),
    buttons: [
        (Position::South, &[33, 42]),
        (Position::East, &[32, 41]),
        (Position::North, &[31, 44]),
        (Position::West, &[30, 43]),
        (Position::L1, &[19]),
        (Position::R1, &[39]),
        (Position::L2, &[20]),
        (Position::R2, &[40]),
        (Position::L3, &[16, 17]),
        (Position::R3, &[34, 35]),
        (Position::Select, &[25]),
        (Position::Start, &[36]),
    ],
    left_out: &[0],
    bounds: ((223, 533), (1825, 1514)),
    anchors: [
        (Position::L1, (467, 702)),
        (Position::R1, (1583, 702)),
        (Position::L2, (499, 635)),
        (Position::R2, (1551, 635)),
        (Position::L3, (571, 848)),
        (Position::R3, (1479, 1113)),
        (Position::Select, (752, 671)),
        (Position::Start, (1299, 665)),
    ],
    turns: (770, 1281),
    directions: (550, 1113),
    face: Face {
        centre: (1401, 848),
        radius: 112,
        line_end: (1511, 868),
    },
};

impl Drawing {
    /// The drawing of a controller with `marks`; the Xbox one's for a
    /// controller not known, whose signs the view leaves out.
    pub fn of(marks: ButtonMarks) -> &'static Self {
        static DRAWINGS: LazyLock<[Drawing; 3]> =
            LazyLock::new(|| [&XBOX, &PLAYSTATION, &NINTENDO].map(File::drawing));
        let [xbox, playstation, nintendo] = &*DRAWINGS;
        match marks {
            ButtonMarks::Unknown | ButtonMarks::Xbox => xbox,
            ButtonMarks::PlayStation => playstation,
            ButtonMarks::Nintendo => nintendo,
        }
    }
}

impl File {
    fn drawing(&self) -> Drawing {
        let directions = Line {
            control: Control::Directions,
            end: self.directions,
            turn: None,
        };
        let buttons = self.anchors.iter().map(|&(button, end)| Line {
            control: Control::front(button),
            end,
            turn: match button {
                Position::Select => Some(self.turns.0),
                Position::Start => Some(self.turns.1),
                _ => None,
            },
        });
        Drawing {
            shapes: self.shapes(),
            bounds: self.bounds,
            lines: std::iter::once(directions).chain(buttons).collect(),
            face: self.face,
            callouts: self.callouts(),
            printed: BTreeMap::new(),
        }
    }

    /// The left stick is above the D-pad on some controllers, under it on
    /// others; their callouts follow, so that no two lines cross.
    fn callouts(&self) -> Callouts {
        let group = |buttons: &[Position]| buttons.iter().copied().map(Control::front).collect();
        let stick = Control::front(Position::L3);
        let is_stick_above = self
            .anchors
            .iter()
            .any(|&(button, end)| button == Position::L3 && end.1 < self.directions.1);
        Callouts {
            left: vec![
                group(&[Position::Select, Position::L2, Position::L1]),
                if is_stick_above {
                    vec![stick, Control::Directions]
                } else {
                    vec![Control::Directions, stick]
                },
            ],
            right: vec![
                group(&[Position::Start, Position::R2, Position::R1]),
                group(&FACE_BUTTONS),
                group(&[Position::R3]),
            ],
        }
    }

    /// The shapes drawn, from the back to the front.
    fn shapes(&self) -> Vec<Shape> {
        elements(self.svg)
            .enumerate()
            .filter(|(index, _)| !self.left_out.contains(index))
            .filter_map(|(index, element)| {
                let owner = self
                    .buttons
                    .iter()
                    .find(|(_, shapes)| shapes.contains(&index));
                let mut classes = element.attribute("class")?.split(' ');
                let fill = classes.next()?;
                Some(Shape {
                    button: owner.map(|&(button, _)| PadButton::Front(button)),
                    path: element.path()?,
                    fill: Tone::of_fill(style(self.svg, fill, "fill")),
                    stroke: Tone::of_stroke(
                        classes
                            .next()
                            .and_then(|stroke| style(self.svg, stroke, "stroke")),
                    ),
                })
            })
            .collect()
    }
}

/// An element that draws something, by its tag and the text of its attributes.
#[derive(Clone, Copy)]
struct Element<'a> {
    tag: &'a str,
    attributes: &'a str,
}

fn elements(svg: &str) -> impl Iterator<Item = Element<'_>> {
    svg.split('<').skip(1).filter_map(|text| {
        let (text, _) = text.split_once('>')?;
        let (tag, attributes) = text.split_at(text.find(char::is_whitespace)?);
        ["path", "circle", "ellipse", "rect", "polygon"]
            .contains(&tag)
            .then_some(Element { tag, attributes })
    })
}

/// The value of `property` that the style sheet of the file gives a class.
fn style<'a>(svg: &'a str, class: &str, property: &str) -> Option<&'a str> {
    let (_, rules) = svg.split_once(&format!(".{class} {{"))?;
    let (rules, _) = rules.split_once('}')?;
    rules
        .split(';')
        .filter_map(|rule| rule.split_once(':'))
        .find_map(|(name, value)| (name == property).then_some(value))
}

impl<'a> Element<'a> {
    fn attribute(self, name: &str) -> Option<&'a str> {
        let (_, value) = self.attributes.split_once(&format!(" {name}=\""))?;
        value.split_once('"').map(|(value, _)| value)
    }

    fn number(self, name: &str) -> Option<f64> {
        self.attribute(name)?.parse().ok()
    }

    /// The element as SVG path data.
    fn path(self) -> Option<String> {
        match self.tag {
            "path" => self.attribute("d").map(str::to_owned),
            "polygon" => Some(format!("M{}z", self.attribute("points")?.trim_end())),
            "rect" => {
                let corner = self.number("rx").unwrap_or_default();
                Some(rounded(
                    (self.number("x")?, self.number("y")?),
                    (self.number("width")?, self.number("height")?),
                    (corner, corner),
                ))
            }
            _ => {
                let radius = |axis| self.number(axis).or_else(|| self.number("r"));
                let (rx, ry) = (radius("rx")?, radius("ry")?);
                Some(rounded(
                    (self.number("cx")? - rx, self.number("cy")? - ry),
                    (2.0 * rx, 2.0 * ry),
                    (rx, ry),
                ))
            }
        }
    }
}

/// A rectangle with corners of `(rx, ry)`, an ellipse when they meet.
pub fn rounded((x, y): (f64, f64), (width, height): (f64, f64), (rx, ry): (f64, f64)) -> String {
    let (across, down) = (width - 2.0 * rx, height - 2.0 * ry);
    if rx == 0.0 {
        return format!("M{x} {y}h{across}v{down}h{}z", -across);
    }
    format!(
        "M{} {y}h{across}a{rx} {ry} 0 0 1 {rx} {ry}v{down}a{rx} {ry} 0 0 1 {} {ry}\
         h{}a{rx} {ry} 0 0 1 {} {}v{}a{rx} {ry} 0 0 1 {rx} {}z",
        x + rx,
        -rx,
        -across,
        -rx,
        -ry,
        -down,
        -ry
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::callouts::Callout;

    const FILES: [&File; 3] = [&XBOX, &PLAYSTATION, &NINTENDO];

    #[test]
    fn every_button_has_a_callout_and_a_line() {
        for marks in ButtonMarks::ALL {
            let drawing = Drawing::of(marks);
            let mut buttons: Vec<_> = drawing.callouts.buttons().map(|(it, _)| it).collect();
            buttons.sort();
            assert_eq!(buttons, Position::ALL.map(PadButton::Front), "{marks:?}");
            for Callout { control, .. } in drawing.callouts.iter() {
                let has_line = drawing.lines.iter().any(|line| line.control == control);
                assert_ne!(has_line, control.is_face(), "{marks:?} {control:?}");
            }
        }
    }

    #[test]
    fn every_button_is_drawn_once_with_an_outline() {
        for file in FILES {
            assert_eq!(file.buttons.map(|(button, _)| button), Position::ALL);
            let shapes = file.shapes();
            for (button, parts) in file.buttons {
                let own: Vec<_> = shapes
                    .iter()
                    .filter(|shape| shape.button == Some(PadButton::Front(button)))
                    .collect();
                assert_eq!(own.len(), parts.len(), "{button:?}");
                assert_eq!(own[0].stroke, Tone::Outline, "{button:?}");
            }
        }
    }

    #[test]
    fn the_face_buttons_have_their_signs() {
        use Position::{East, North, South, West};
        for marks in ButtonMarks::ALL {
            let shapes = &Drawing::of(marks).shapes;
            for button in [South, East, North, West] {
                let signs = shapes.iter().filter(|shape| {
                    shape.button == Some(PadButton::Front(button))
                        && (shape.fill == Tone::Sign || shape.stroke == Tone::Sign)
                });
                assert_eq!(signs.count(), 1, "{marks:?} {button:?}");
            }
        }
    }

    #[test]
    fn every_element_drawn_has_a_path() {
        for file in FILES {
            let drawn = elements(file.svg).count() - file.left_out.len();
            let shapes = file.shapes();
            assert_eq!(shapes.len(), drawn);
            assert!(shapes.iter().all(|shape| shape.path.starts_with('M')));
            assert!(
                shapes
                    .iter()
                    .all(|shape| (shape.fill, shape.stroke) != (Tone::Nothing, Tone::Nothing))
            );
        }
    }

    #[test]
    fn simple_shapes_become_paths() {
        let paths: Vec<_> = elements(
            r#"<svg><rect x="1" y="2" width="8" height="4"/><circle cx="5" cy="5" r="5"/>
               <polygon points="0,0 1,1 0,1 "/></svg>"#,
        )
        .map(Element::path)
        .collect();
        assert_eq!(paths[0].as_deref(), Some("M1 2h8v4h-8z"));
        assert_eq!(
            paths[1].as_deref(),
            Some("M5 0h0a5 5 0 0 1 5 5v0a5 5 0 0 1 -5 5h-0a5 5 0 0 1 -5 -5v-0a5 5 0 0 1 5 -5z")
        );
        assert_eq!(paths[2].as_deref(), Some("M0,0 1,1 0,1z"));
    }
}
