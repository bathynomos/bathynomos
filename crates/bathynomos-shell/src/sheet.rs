//! The sheets that describe the controls of a machine
//! (`protocols/controller-sheet.md`), read as drawings.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use bathynomos_design::glyphs;
use bathynomos_games::PadButton;
use serde::Deserialize;

use crate::callouts::{Callouts, Control, FACE_BUTTONS};
use crate::drawing::{Drawing, Face, Line, Point, Printed, Shape, Tone, rounded};

/// The units of a drawing in a millimetre: its lines are then about as thick
/// as those of the vendored drawings.
const UNITS: f64 = 8.0;
/// The space between the face buttons and the circle around them, in
/// millimetres.
const FACE_MARGIN: f64 = 2.0;
/// No machine reaches further from the point it is measured from, in
/// millimetres.
const REACH: f64 = 1000.0;
/// Longer words would leave no room in a callout for what the button does.
const LONGEST_WORD: usize = 6;

#[derive(Debug, thiserror::Error)]
pub enum SheetError {
    #[error("the name is not that of a sheet")]
    Name,
    #[error("cannot read it: {0}")]
    Read(#[from] io::Error),
    #[error("it is not valid: {0}")]
    Invalid(#[from] toml::de::Error),
    #[error("{0:?} is not both listed once and drawn")]
    Control(Control),
    #[error("{0:?} has no line, or is a face button and has one")]
    Line(Control),
    #[error("the four face buttons do not follow each other in a group on the right")]
    Face,
    #[error("there is no glyph {0:?}")]
    Glyph(String),
    #[error("{0:?} is not a word of at most {LONGEST_WORD} letters")]
    Word(String),
    #[error("{0:?} has both a glyph and a word")]
    Marks(Control),
    #[error("{0:?} has no glyph nor word, which no label tells")]
    Unnamed(Control),
    #[error("what is printed on the directions is not to choose")]
    Directions,
    #[error("a place or a size is out of range")]
    Range,
}

/// Lengths are in millimetres, from any point of the machine.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    left: Vec<Vec<Control>>,
    right: Vec<Vec<Control>>,
    controls: BTreeMap<Control, Described>,
    /// From the back to the front.
    parts: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Described {
    /// What is printed on it, when the labels of the controller do not tell:
    /// a glyph or a word.
    glyph: Option<String>,
    word: Option<String>,
    /// Where its line ends.
    line: Option<(f64, f64)>,
    /// Where its line leaves the level, when it does not go beside the
    /// machine.
    turn: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    kind: Kind,
    control: Option<Control>,
    outline: Outline,
    /// The glyph printed on it, which brings its own outline.
    sign: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Body,
    /// What the body holds beside its buttons, such as a screen.
    Inset,
    Button,
    /// The top of a stick.
    Cap,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum Outline {
    Rectangle {
        /// The left and the top.
        at: (f64, f64),
        size: (f64, f64),
        /// The radius of its corners.
        #[serde(default)]
        corner: f64,
    },
    Circle {
        centre: (f64, f64),
        radius: f64,
    },
    /// Two bars, each a third as wide as it is long.
    Cross {
        centre: (f64, f64),
        length: f64,
    },
}

/// The drawing of the machine whose sheet in `directory` is called `name`.
pub fn read(directory: &Path, name: &str) -> Result<Drawing, SheetError> {
    // It comes from a property of a device.
    if name.contains(['/', '\0']) {
        return Err(SheetError::Name);
    }
    parse(&fs::read_to_string(directory.join(format!("{name}.toml")))?)
}

fn parse(text: &str) -> Result<Drawing, SheetError> {
    let sheet: Sheet = toml::from_str(text)?;
    let callouts = Callouts {
        left: sheet.left,
        right: sheet.right,
    };
    let listed: Vec<Control> = callouts.iter().map(|callout| callout.control).collect();
    let drawn = || sheet.parts.iter().filter_map(|part| part.control);
    let is_listed_once = |control| listed.iter().filter(|&&it| it == control).count() == 1;
    let all = listed
        .iter()
        .copied()
        .chain(drawn())
        .chain(sheet.controls.keys().copied())
        .chain([Control::Directions]);
    for control in all {
        if !is_listed_once(control) || !drawn().any(|it| it == control) {
            return Err(SheetError::Control(control));
        }
    }
    let described = |control| sheet.controls.get(&control);
    let mut lines = Vec::new();
    let mut printed = BTreeMap::new();
    for &control in &listed {
        let line = described(control).and_then(|it| Some((it.line?, it.turn)));
        let turn = described(control).and_then(|it| it.turn);
        if line.is_some() == control.is_face() || (line.is_none() && turn.is_some()) {
            return Err(SheetError::Line(control));
        }
        if let Some((end, turn)) = line
            && ![end.0, end.1, turn.unwrap_or_default()]
                .into_iter()
                .all(is_within_reach)
        {
            return Err(SheetError::Range);
        }
        let mark = match described(control) {
            Some(described) => described.mark(control)?,
            None => None,
        };
        match (control, mark) {
            (Control::Button(PadButton::Back(_)), None) => {
                return Err(SheetError::Unnamed(control));
            }
            (Control::Directions, Some(_)) => return Err(SheetError::Directions),
            (Control::Button(button), Some(mark)) => {
                printed.insert(button, mark);
            }
            (_, None) => {}
        }
        lines.extend(line.map(|(end, turn)| Line {
            control,
            end: point(end),
            turn: turn.map(units),
        }));
    }
    if !sheet.parts.iter().all(|part| part.outline.is_possible()) {
        return Err(SheetError::Range);
    }
    let mut shapes = Vec::new();
    for part in &sheet.parts {
        part.draw(&mut shapes)?;
    }
    Ok(Drawing {
        shapes,
        bounds: bounds(&sheet.parts),
        lines,
        face: face(&callouts, &sheet.parts).ok_or(SheetError::Face)?,
        callouts,
        printed,
    })
}

impl Described {
    /// What is printed on `control`, if the sheet tells.
    fn mark(&self, control: Control) -> Result<Option<Printed>, SheetError> {
        match (&self.glyph, &self.word) {
            (None, None) => Ok(None),
            (Some(_), Some(_)) => Err(SheetError::Marks(control)),
            (Some(name), None) if glyphs::path(name).is_none() => {
                Err(SheetError::Glyph(name.clone()))
            }
            (Some(name), None) => Ok(Some(Printed::Glyph(name.clone()))),
            (None, Some(word)) if !is_word(word) => Err(SheetError::Word(word.clone())),
            (None, Some(word)) => Ok(Some(Printed::Word(word.clone()))),
        }
    }
}

/// Whether a callout can show `word`.
fn is_word(word: &str) -> bool {
    (1..=LONGEST_WORD).contains(&word.chars().count()) && word.chars().all(char::is_alphanumeric)
}

impl Part {
    fn draw(&self, shapes: &mut Vec<Shape>) -> Result<(), SheetError> {
        let button = match self.control {
            Some(Control::Button(button)) => Some(button),
            Some(Control::Directions) | None => None,
        };
        let (fill, stroke) = match self.kind {
            Kind::Body => (Tone::Body, Tone::Edge),
            Kind::Inset => (Tone::Well, Tone::Edge),
            Kind::Button if self.sign.is_some() => (Tone::Well, Tone::Nothing),
            Kind::Button => (Tone::Well, Tone::Outline),
            Kind::Cap => (Tone::Cap, Tone::Outline),
        };
        shapes.push(Shape {
            button,
            path: self.outline.path(),
            fill,
            stroke,
        });
        if let Some(name) = &self.sign {
            let glyph = glyphs::path(name).ok_or_else(|| SheetError::Glyph(name.clone()))?;
            shapes.push(Shape {
                button,
                path: self.outline.fit(glyph),
                fill: Tone::Sign,
                stroke: Tone::Nothing,
            });
        }
        Ok(())
    }
}

impl Outline {
    /// Whether it is within reach and has a size that its corners leave room
    /// for.
    fn is_possible(self) -> bool {
        let [left, top, right, bottom] = self.edges();
        let corner = match self {
            Self::Rectangle { corner, .. } => corner,
            Self::Circle { .. } | Self::Cross { .. } => 0.0,
        };
        self.edges().into_iter().all(is_within_reach)
            && left < right
            && top < bottom
            && (0.0..=(right - left).min(bottom - top) / 2.0).contains(&corner)
    }

    /// Its left, top, right and bottom.
    fn edges(self) -> [f64; 4] {
        let around = |(x, y), reach| [x - reach, y - reach, x + reach, y + reach];
        match self {
            Self::Rectangle {
                at: (x, y),
                size: (width, height),
                ..
            } => [x, y, x + width, y + height],
            Self::Circle { centre, radius } => around(centre, radius),
            Self::Cross { centre, length } => around(centre, length / 2.0),
        }
    }

    fn centre(self) -> (f64, f64) {
        let [left, top, right, bottom] = self.edges();
        ((left + right) / 2.0, (top + bottom) / 2.0)
    }

    /// As SVG path data, in the units of a drawing.
    fn path(self) -> String {
        let [left, top, right, bottom] = self.edges().map(|edge| edge * UNITS);
        let size = (right - left, bottom - top);
        let rounded = |corner: f64| rounded((left, top), size, (corner, corner));
        match self {
            Self::Rectangle { corner, .. } => rounded(corner * UNITS),
            Self::Circle { radius, .. } => rounded(radius * UNITS),
            Self::Cross { length, .. } => {
                let bar = length * UNITS / 3.0;
                format!(
                    "M{} {top}h{bar}v{bar}h{bar}v{bar}h-{bar}v{bar}h-{bar}v-{bar}h-{bar}v-{bar}h{bar}z",
                    left + bar
                )
            }
        }
    }

    /// The path data of a glyph, whose coordinates are absolute, as large as
    /// the outline is high and in the middle of it.
    fn fit(self, glyph: &str) -> String {
        let [_, top, _, bottom] = self.edges();
        let scale = (bottom - top) * UNITS / f64::from(glyphs::DRAWING_SIZE);
        let middle = f64::from(glyphs::MARGIN) + f64::from(glyphs::DRAWING_SIZE) / 2.0;
        let (x, y) = self.centre();
        let mut origins = [x, y].into_iter().cycle();
        let mut path = String::new();
        for token in glyph.split_whitespace() {
            let number = token.trim_start_matches(char::is_alphabetic);
            path.push_str(&token[..token.len() - number.len()]);
            if let (Ok(number), Some(origin)) = (number.parse::<f64>(), origins.next()) {
                let placed = origin * UNITS + (number - middle) * scale;
                path.push_str(&format!("{placed:.2} "));
            }
        }
        path
    }
}

/// The circle around the face buttons, if the page can give them one line:
/// they follow each other on the right.
fn face(callouts: &Callouts, parts: &[Part]) -> Option<Face> {
    let buttons = FACE_BUTTONS.map(Control::front);
    callouts
        .right
        .iter()
        .find(|group| group.windows(buttons.len()).any(|it| it == buttons))?;
    let outlines: Vec<Outline> = parts
        .iter()
        .filter(|part| part.control.is_some_and(Control::is_face))
        .map(|part| part.outline)
        .collect();
    let [left, top, right, bottom] = edges(outlines.into_iter())?;
    let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
    let radius = (right - left).max(bottom - top) / 2.0 + FACE_MARGIN;
    Some(Face {
        centre: point((x, y)),
        radius: units(radius),
        line_end: point((x + radius, y)),
    })
}

fn bounds(parts: &[Part]) -> (Point, Point) {
    let outlines = parts.iter().map(|part| part.outline);
    let [left, top, right, bottom] = edges(outlines).unwrap_or_default();
    (point((left, top)), point((right, bottom)))
}

/// The left, top, right and bottom of what holds all the outlines.
fn edges(outlines: impl Iterator<Item = Outline>) -> Option<[f64; 4]> {
    outlines.map(Outline::edges).reduce(|all, one| {
        [
            all[0].min(one[0]),
            all[1].min(one[1]),
            all[2].max(one[2]),
            all[3].max(one[3]),
        ]
    })
}

/// False for what is not a number, too.
fn is_within_reach(place: f64) -> bool {
    place.abs() <= REACH
}

/// A length of a sheet, in the units of a drawing.
#[expect(
    clippy::cast_possible_truncation,
    reason = "machines are not that large"
)]
fn units(length: f64) -> i32 {
    (length * UNITS).round() as i32
}

fn point((x, y): (f64, f64)) -> Point {
    (units(x), units(y))
}

#[cfg(test)]
pub(crate) mod tests {
    use bathynomos_games::{BackButton, Position};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Where the image has its sheets.
    const SHEETS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../image/mkosi.extra/usr/share/bathynomos/controllers"
    );

    /// A handheld with buttons on its back and a single stick.
    const HANDHELD: &str = r#"
        left = [["select", "l2", "l1", "directions"], ["l4"]]
        right = [["start", "r2", "r1"], ["north", "west", "east", "south"], ["r3"]]

        [controls]
        select = { line = [4, 2], turn = 3 }
        l2 = { line = [0, 0] }
        l1 = { line = [0, 1] }
        directions = { line = [1, 5] }
        l4 = { glyph = "steamdeck_button_l4", line = [-1.5, 8] }
        start = { word = "START", line = [16, 2] }
        r2 = { line = [20, 0] }
        r1 = { line = [20, 1] }
        r3 = { line = [14, 8] }

        [[parts]]
        kind = "button"
        control = "l4"
        outline = { rectangle = { at = [-2, 6], size = [4, 4], corner = 1 } }
        [[parts]]
        kind = "body"
        outline = { rectangle = { at = [0, 0], size = [20, 10] } }
        [[parts]]
        kind = "button"
        control = "directions"
        outline = { cross = { centre = [3, 5], length = 3 } }
        [[parts]]
        kind = "button"
        control = "south"
        outline = { circle = { centre = [16, 7], radius = 0.75 } }
        sign = "xbox_button_a_outline"
        [[parts]]
        kind = "button"
        control = "east"
        outline = { circle = { centre = [18, 5], radius = 0.75 } }
        [[parts]]
        kind = "button"
        control = "north"
        outline = { circle = { centre = [16, 3], radius = 0.75 } }
        [[parts]]
        kind = "button"
        control = "west"
        outline = { circle = { centre = [14, 5], radius = 0.75 } }
    "#;

    /// Buttons that `HANDHELD` leaves to be drawn.
    const PLAIN: [&str; 7] = ["select", "l2", "l1", "start", "r2", "r1", "r3"];

    fn handheld() -> String {
        PLAIN.iter().fold(HANDHELD.to_owned(), |sheet, control| {
            sheet
                + &format!(
                    "\n[[parts]]\nkind = \"button\"\ncontrol = \"{control}\"\n\
                     outline = {{ circle = {{ centre = [9, 1], radius = 0.5 }} }}\n"
                )
        })
    }

    /// One whose left side has L4 as its fifth button, for other tests.
    pub(crate) fn machine() -> Result<Drawing, SheetError> {
        read(Path::new(SHEETS), "steam-deck")
    }

    #[test]
    fn every_sheet_of_the_image_is_read() -> TestResult {
        for file in fs::read_dir(SHEETS)? {
            let path = file?.path();
            let name = path.file_stem().and_then(|name| name.to_str());
            read(Path::new(SHEETS), name.ok_or("a name")?)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(())
    }

    #[test]
    fn the_sheets_that_the_image_names_are_there() -> TestResult {
        let hwdb = fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../image/mkosi.extra/usr/lib/udev/hwdb.d/70-bathynomos-button-labels.hwdb"
        ))?;
        let named: Vec<_> = hwdb
            .lines()
            .filter_map(|line| line.strip_prefix(" BATHYNOMOS_CONTROLLER_SHEET="))
            .collect();
        assert!(!named.is_empty());
        for name in named {
            assert!(read(Path::new(SHEETS), name).is_ok(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_sheet_becomes_a_drawing() -> TestResult {
        let drawing = parse(&handheld())?;
        assert_eq!(drawing.bounds, ((-16, 0), (160, 80)));
        assert_eq!(
            drawing.face,
            Face {
                centre: (128, 40),
                radius: 38,
                line_end: (166, 40),
            }
        );
        let l4 = PadButton::Back(BackButton::L4);
        assert_eq!(
            drawing.printed,
            BTreeMap::from([
                (l4, Printed::Glyph("steamdeck_button_l4".to_owned())),
                (
                    PadButton::Front(Position::Start),
                    Printed::Word("START".to_owned())
                ),
            ])
        );
        let line = |button| {
            let control = Control::Button(button);
            drawing
                .lines
                .iter()
                .find(move |line| line.control == control)
        };
        assert_eq!(
            line(l4).map(|it| (it.end, it.turn)),
            Some(((-12, 64), None))
        );
        assert_eq!(
            line(PadButton::Front(Position::Select)).map(|it| (it.end, it.turn)),
            Some(((32, 16), Some(24)))
        );
        assert_eq!(drawing.shapes[0].button, Some(l4), "behind the body");
        assert_eq!(drawing.shapes[2].path, "M20 28h8v8h8v8h-8v8h-8v-8h-8v-8h8z");
        Ok(())
    }

    #[test]
    fn a_sign_fills_the_button_it_is_on() -> TestResult {
        let drawing = parse(&handheld())?;
        let south = Some(PadButton::Front(Position::South));
        let mut shapes = drawing.shapes.iter().filter(|shape| shape.button == south);
        let button = shapes.next().ok_or("the button")?;
        let sign = shapes.next().ok_or("its sign")?;
        assert_eq!((button.stroke, sign.fill), (Tone::Nothing, Tone::Sign));
        // Its right edge, then a curve down.
        assert!(
            sign.path.starts_with("M134.00 56.00 Q134.00 "),
            "{}",
            sign.path
        );
        Ok(())
    }

    #[test]
    fn refuses_a_sheet_that_the_page_cannot_show() {
        let sheet = handheld();
        assert!(parse(&sheet).is_ok());
        for (part, instead, error) in [
            ("[\"l4\"]", "[\"l4\", \"l4\"]", "listed once"),
            ("[\"l4\"]", "[\"l4\", \"l5\"]", "listed once"),
            ("[\"r3\"]", "[]", "listed once"),
            (", \"directions\"]", "]", "listed once"),
            ("control = \"r3\"", "control = \"r2\"", "listed once"),
            ("l1 = { line = [0, 1] }", "", "no line"),
            (
                "[\"north\", \"west\",",
                "[\"west\", \"north\",",
                "face buttons",
            ),
            ("steamdeck_button_l4", "unknown", "no glyph"),
            ("a_outline", "none", "no glyph"),
            ("kind = \"body\"", "kind = \"case\"", "not valid"),
            ("glyph = \"steamdeck_button_l4\", ", "", "has no glyph"),
            ("word = \"START\"", "word = \"\"", "not a word"),
            ("word = \"START\"", "word = \"OPTIONS\"", "not a word"),
            ("word = \"START\"", "word = \"ST RT\"", "not a word"),
            (
                "glyph = \"steamdeck_button_l4\"",
                "glyph = \"steamdeck_button_l4\", word = \"L4\"",
                "both a glyph and a word",
            ),
            (
                "directions = { ",
                "directions = { glyph = \"xbox_dpad\", ",
                "not to choose",
            ),
            (
                "directions = { ",
                "directions = { word = \"PAD\", ",
                "not to choose",
            ),
            (
                "r3 = { line",
                "south = { line = [1, 1] }\nr3 = { line",
                "no line",
            ),
            (
                "r3 = { line",
                "south = { turn = 1 }\nr3 = { line",
                "no line",
            ),
            ("line = [20, 0]", "line = [nan, 0]", "out of range"),
            ("turn = 3", "turn = inf", "out of range"),
            ("size = [20, 10]", "size = [-20, 10]", "out of range"),
            ("size = [20, 10]", "size = [2e9, 10]", "out of range"),
            ("corner = 1", "corner = 2.5", "out of range"),
            ("corner = 1", "corner = -1", "out of range"),
            ("length = 3", "length = -3", "out of range"),
            ("radius = 0.75", "radius = nan", "out of range"),
        ] {
            assert!(sheet.contains(part), "{part}");
            let refused = parse(&sheet.replace(part, instead)).map(|_| ());
            let told = refused.map_err(|error| error.to_string());
            assert!(
                told.as_ref().is_err_and(|told| told.contains(error)),
                "{instead}: {told:?}"
            );
        }
    }

    #[test]
    fn a_name_leads_nowhere_else() {
        for name in ["../controllers/steam-deck", "/etc/passwd"] {
            assert!(matches!(
                read(Path::new(SHEETS), name),
                Err(SheetError::Name)
            ));
        }
        assert!(matches!(
            read(Path::new(SHEETS), "none"),
            Err(SheetError::Read(_))
        ));
    }
}
