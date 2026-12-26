//! Reads the four digits of a pairing from a picture of the screen, as the player does: the
//! console shows them nowhere else.

use ab_glyph::{Font, FontRef, Point, PxScale, VariableFont, point};
use anyhow::{Context, Result};

use super::picture::Picture;

/// How many digits a pairing has.
const COUNT: usize = 4;

/// Typeface and weight of the interface (`docs/design/design-system.md`).
const TYPEFACE: &[u8] = include_bytes!("../../../image/typeface/Manrope.ttf");
const WEIGHT: f32 = 500.0;

/// Smallest height of the digits, in thousandths of the height of the picture: the display type
/// has 43, and the capitals of a title 29.
const MIN_HEIGHT: usize = 36;

/// Largest difference between the heights of two digits, and between their bottoms, in percent
/// of the height: the round ones reach further.
const HEIGHT_SPREAD: usize = 6;

/// Largest share of a digit's surface, in percent, in which it may differ from the typeface's.
/// What Qt draws differs by 28 at most, and from any other digit by 41 at least.
const MAX_DIFFERENCE: f32 = 35.0;

/// Scale at which the typeface is measured, in pixels.
const MEASURE_SCALE: f32 = 2000.0;

/// A shape on the screen: how much of each pixel of its box it covers, from 0 to 1.
struct Shape {
    left: usize,
    bottom: usize,
    width: usize,
    height: usize,
    coverage: Vec<f32>,
}

/// The digits that `picture` shows larger than any other text, if it shows some.
pub fn read(picture: &Picture) -> Result<Option<String>> {
    let shapes = shapes(picture);
    let Some(tallest) = shapes.iter().map(|shape| shape.height).max() else {
        return Ok(None);
    };
    let spread = |a: usize, b: usize| a.abs_diff(b) * 100 <= tallest * HEIGHT_SPREAD;
    let digits: Vec<&Shape> = shapes
        .iter()
        .filter(|shape| spread(shape.height, tallest))
        .collect();
    if digits.len() != COUNT || !digits.iter().all(|a| spread(a.bottom, digits[0].bottom)) {
        return Ok(None);
    }
    let typeface = typeface()?;
    let mut read = String::new();
    for shape in digits {
        match digit(&typeface, shape)? {
            Some(digit) => read.push(digit),
            None => return Ok(None),
        }
    }
    Ok(Some(read))
}

fn typeface() -> Result<FontRef<'static>> {
    let mut typeface = FontRef::try_from_slice(TYPEFACE).context("the typeface cannot be read")?;
    typeface.set_variation(b"wght", WEIGHT);
    Ok(typeface)
}

/// The digit that `shape` is like, if it is like one.
fn digit(typeface: &FontRef<'_>, shape: &Shape) -> Result<Option<char>> {
    let mut best = (MAX_DIFFERENCE, None);
    for digit in '0'..='9' {
        let drawn = draw(typeface, digit, shape.height)?;
        let at = |shape: &Shape, x: usize, y: usize| {
            let inside = x < shape.width && y < shape.height;
            if inside {
                shape.coverage[y * shape.width + x]
            } else {
                0.0
            }
        };
        let mut differs = 0.0;
        for y in 0..shape.height.max(drawn.height) {
            for x in 0..shape.width.max(drawn.width) {
                differs += (at(shape, x, y) - at(&drawn, x, y)).abs();
            }
        }
        let surface: f32 = drawn.coverage.iter().sum();
        let difference = differs * 100.0 / surface;
        if difference < best.0 {
            best = (difference, Some(digit));
        }
    }
    Ok(best.1)
}

/// `digit` as the typeface draws it `height` pixels high, from the corner of its box.
fn draw(typeface: &FontRef<'_>, digit: char, height: usize) -> Result<Shape> {
    let outline = |scale: f32, position: Point| {
        let glyph = typeface
            .glyph_id(digit)
            .with_scale_and_position(PxScale::from(scale), position);
        typeface
            .outline_glyph(glyph)
            .with_context(|| format!("the typeface has no {digit}"))
    };
    // At this scale, the pixels that bound the outline are as good as the outline itself.
    let bounds = outline(MEASURE_SCALE, point(0.0, 0.0))?.px_bounds();
    let ratio = height as f32 / bounds.height();
    let corner = point(-bounds.min.x * ratio, -bounds.min.y * ratio);
    let outline = outline(MEASURE_SCALE * ratio, corner)?;
    let origin = outline.px_bounds().min;
    let width = (bounds.width() * ratio).ceil() as usize;
    let mut coverage = vec![0.0; width * height];
    outline.draw(|x, y, covered| {
        let (x, y) = (origin.x + x as f32, origin.y + y as f32);
        let inside = x >= 0.0 && y >= 0.0 && x < width as f32 && y < height as f32;
        if inside {
            coverage[y as usize * width + x as usize] = covered.min(1.0);
        }
    });
    Ok(Shape {
        left: 0,
        bottom: height,
        width,
        height,
        coverage,
    })
}

/// The bright shapes of `picture` that are as high as the digits at least, from the left.
fn shapes(picture: &Picture) -> Vec<Shape> {
    let (width, height) = picture.upright_size();
    let light = |x, y| f32::from(picture.upright(x, y)[1]) / 255.0;
    let mut seen: Vec<bool> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| light(x, y) < 0.5)
        .collect();
    let mut shapes = Vec::new();
    for start in 0..seen.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut left_to_see = vec![start];
        let (mut left, mut right) = (width, 0);
        let (mut top, mut bottom) = (height, 0);
        while let Some(at) = left_to_see.pop() {
            let (x, y) = (at % width, at / width);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            for y in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for x in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    if !std::mem::replace(&mut seen[y * width + x], true) {
                        left_to_see.push(y * width + x);
                    }
                }
            }
        }
        let size = (right + 1 - left, bottom + 1 - top);
        if size.1 * 1000 >= height * MIN_HEIGHT {
            shapes.push(Shape {
                left,
                bottom,
                width: size.0,
                height: size.1,
                coverage: (top..=bottom)
                    .flat_map(|y| (left..=right).map(move |x| (x, y)))
                    .map(|(x, y)| light(x, y))
                    .collect(),
            });
        }
    }
    shapes.sort_by_key(|shape| shape.left);
    shapes
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::vm::output::parse;

    /// `digits.png` is what Qt draws of 7 0 9 3, in the display type, tabular, beside a title
    /// and lines of text.
    #[test]
    fn reads_what_qt_draws() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/vm/digits.png");
        let picture = Picture::read(&path, &parse("Virtual-1=1920x1080"))?;
        assert_eq!(read(&picture)?.as_deref(), Some("7093"));
        Ok(())
    }

    #[test]
    fn tells_every_digit_from_the_others() -> Result<()> {
        let typeface = typeface()?;
        for expected in '0'..='9' {
            // As high as in the display type, then as the tabular digits of a Steam Deck.
            for height in [46, 34] {
                let shape = draw(&typeface, expected, height)?;
                assert_eq!(digit(&typeface, &shape)?, Some(expected));
            }
        }
        Ok(())
    }

    #[test]
    fn a_letter_is_no_digit() -> Result<()> {
        let typeface = typeface()?;
        for letter in ['P', 'T', 'h', 'M'] {
            assert_eq!(digit(&typeface, &draw(&typeface, letter, 46)?)?, None);
        }
        Ok(())
    }
}
