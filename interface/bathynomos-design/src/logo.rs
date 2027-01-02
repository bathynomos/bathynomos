//! BathynomOS's logo: the name, whose O is a woodlouse rolled into a ball, in the units of
//! its files, where the capitals are [`HEIGHT`] high.

use std::fmt::Write;

use crate::svg::{attribute, element};

/// The height of the capitals in every file.
pub const HEIGHT: f64 = 1000.0;

/// The radius of the ball in every file. Its middle is half as high as the capitals.
pub const BALL_RADIUS: f64 = 580.0;

/// The woodlouse as it walks in and rolls up.
const WOODLOUSE: &str = include_str!("../assets/logo/woodlouse.svg");

/// How far a foot goes from its place at each step.
const STEP: f64 = 36.0;

/// An optical size of the logo: its strokes are heavier as it gets smaller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Size {
    Large,
    Medium,
    Small,
}

impl Size {
    /// The size for capitals of `pixels`.
    pub fn of(pixels: f64) -> Size {
        if pixels >= 96.0 {
            Size::Large
        } else if pixels >= 40.0 {
            Size::Medium
        } else {
            Size::Small
        }
    }

    fn file(self) -> &'static str {
        match self {
            Size::Large => include_str!("../assets/logo/large.svg"),
            Size::Medium => include_str!("../assets/logo/medium.svg"),
            Size::Small => include_str!("../assets/logo/small.svg"),
        }
    }
}

/// The SVG path data of the letters around the ball.
pub fn letters(size: Size) -> Option<&'static str> {
    path(size.file(), "letters")
}

/// The width of the name.
pub fn width(size: Size) -> Option<f64> {
    let mut view_box = attribute(size.file(), "viewBox")?.split(' ');
    view_box.nth(2)?.parse().ok()
}

/// Where the middle of the ball is, across.
pub fn middle(size: Size) -> Option<f64> {
    let (left, right) = points(path(size.file(), "ball")?)?
        .iter()
        .fold((f64::MAX, f64::MIN), |(left, right), (x, _)| {
            (left.min(*x), right.max(*x))
        });
    Some(f64::midpoint(left, right))
}

/// The colour of the eye, which no other element of the interface has.
pub fn eye_color() -> Option<&'static str> {
    attribute(element(Size::Large.file(), "eye")?, "fill")
}

/// The ball, its eye `shut` from 0 to 1. The place of the eye is a hole in it, by the
/// even-odd rule.
pub fn ball(size: Size, shut: f64) -> Option<String> {
    with_socket(size.file(), "ball", shut)
}

/// The eye of the ball, `shut` from 0 to 1.
pub fn eye(size: Size, shut: f64) -> Option<String> {
    between(size.file(), "eye", shut)
}

/// The body of the woodlouse as it walks, as [`ball`].
pub fn walking(shut: f64) -> Option<String> {
    with_socket(WOODLOUSE, "walking", shut)
}

/// Its eye as it walks, `shut` from 0 to 1.
pub fn walking_eye(shut: f64) -> Option<String> {
    between(WOODLOUSE, "eye", shut)
}

/// Its antennae as it walks, to stroke.
pub fn antennae() -> Option<&'static str> {
    path(WOODLOUSE, "antennae")
}

/// Its legs, to stroke, `time` seconds after it began to walk.
pub fn legs(time: f64) -> Option<String> {
    let legs = points(path(WOODLOUSE, "legs")?)?;
    let mut path = String::new();
    for (index, [hip, foot]) in legs.as_chunks().0.iter().enumerate() {
        let step = STEP * (time * 17.0 + index as f64 * 1.9).sin();
        let (x, y) = hip;
        write!(path, "M{x:.1} {y:.1}L{:.1} {:.1}", foot.0 + step, foot.1).ok()?;
    }
    Some(path)
}

/// The width of the strokes of its `legs` or `antennae`.
pub fn stroke_width(part: &str) -> Option<f64> {
    attribute(element(WOODLOUSE, part)?, "stroke-width")?
        .parse()
        .ok()
}

/// The poses in which it rolls up, in order.
pub fn curl(pose: usize) -> Option<&'static str> {
    path(WOODLOUSE, &format!("curl-{pose}"))
}

/// How many poses there are.
pub fn curl_poses() -> usize {
    (1..).take_while(|pose| curl(*pose).is_some()).count()
}

fn path(file: &'static str, part: &str) -> Option<&'static str> {
    attribute(element(file, part)?, "d")
}

/// `part` with the socket of its eye, `shut` from 0 to 1.
fn with_socket(file: &'static str, part: &str, shut: f64) -> Option<String> {
    Some(path(file, part)?.to_owned() + &between(file, "socket", shut)?)
}

/// What is `shut` of the way from `part` to the same part once shut, point by point.
fn between(file: &'static str, part: &str, shut: f64) -> Option<String> {
    let open = path(file, part)?;
    let ends = points(path(file, &format!("{part}-shut"))?)?;
    let mut moved = points(open)?.into_iter().zip(ends).map(|(from, to)| {
        (
            from.0 + (to.0 - from.0) * shut,
            from.1 + (to.1 - from.1) * shut,
        )
    });
    let mut path = String::new();
    for command in open.chars().filter(char::is_ascii_alphabetic) {
        path.push(command);
        for index in 0..arguments(command)? {
            let (x, y) = moved.next()?;
            let space = if index == 0 { "" } else { " " };
            write!(path, "{space}{x:.1} {y:.1}").ok()?;
        }
    }
    Some(path)
}

/// How many points a command of the files takes.
fn arguments(command: char) -> Option<usize> {
    match command {
        'M' | 'L' => Some(1),
        'C' => Some(3),
        'Z' => Some(0),
        _ => None,
    }
}

fn points(path: &str) -> Option<Vec<(f64, f64)>> {
    let numbers = path
        .split(|c: char| c == ' ' || c.is_ascii_alphabetic())
        .filter(|number| !number.is_empty())
        .map(|number| number.parse().ok())
        .collect::<Option<Vec<f64>>>()?;
    Some(numbers.as_chunks().0.iter().map(|&[x, y]| (x, y)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [Size; 3] = [Size::Large, Size::Medium, Size::Small];

    #[test]
    fn every_size_has_every_part() {
        for size in SIZES {
            assert!(letters(size).is_some(), "{size:?}");
            assert!(ball(size, 0.0).is_some(), "{size:?}");
            assert!(eye(size, 0.0).is_some(), "{size:?}");
            assert!(width(size).is_some_and(|width| width > 8.0 * HEIGHT));
        }
        assert_eq!(eye_color(), Some("#4fe0d6"));
    }

    #[test]
    fn the_ball_is_where_the_files_say() {
        for size in SIZES {
            let ball = path(size.file(), "ball")
                .and_then(points)
                .unwrap_or_default();
            let middle = middle(size).unwrap_or_default();
            assert!(!ball.is_empty());
            for (x, y) in ball {
                let far = (x - middle).hypot(y - HEIGHT / 2.0);
                assert!(far < BALL_RADIUS + 2.0, "{far} in {size:?}");
            }
        }
    }

    #[test]
    fn an_eye_goes_from_open_to_shut() {
        let read = |path: Option<&str>| path.and_then(points);
        for size in SIZES {
            for (shut, part) in [(0.0, "eye"), (1.0, "eye-shut")] {
                let drawn = read(path(size.file(), part));
                assert!(drawn.is_some());
                assert_eq!(read(eye(size, shut).as_deref()), drawn, "{size:?}");
            }
        }
    }

    #[test]
    fn the_woodlouse_walks_then_rolls_up() {
        assert!(walking(0.0).is_some() && walking_eye(1.0).is_some());
        assert!(antennae().is_some());
        assert!(stroke_width("legs") > stroke_width("antennae"));
        assert!(stroke_width("antennae").is_some());
        assert_ne!(legs(0.0), legs(0.1));
        assert_eq!(curl_poses(), 13);
    }

    #[test]
    fn the_strokes_get_heavier_as_the_logo_gets_smaller() {
        assert_eq!(Size::of(150.0), Size::Large);
        assert_eq!(Size::of(52.0), Size::Medium);
        assert_eq!(Size::of(24.0), Size::Small);
    }
}
