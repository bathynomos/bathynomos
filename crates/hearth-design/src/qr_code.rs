//! QR codes, as the rows of dark modules that the view fills: exact
//! rectangles, which a path renderer would smooth.

use qrcodegen::{QrCode, QrCodeEcc};

/// The light margin that a reader needs around a code, in modules.
const QUIET_ZONE: i32 = 4;

/// A code with its quiet zone, in units of one module.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Drawing {
    /// The side of the whole square.
    pub side: i32,
    pub runs: Vec<Run>,
}

/// Dark modules side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub left: i32,
    pub top: i32,
    pub length: i32,
}

/// Draws the code that reads `text`; none for a text too long for one.
pub fn drawing(text: &str) -> Option<Drawing> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let mut runs: Vec<Run> = Vec::new();
    for y in 0..code.size() {
        for x in (0..code.size()).filter(|&x| code.get_module(x, y)) {
            let (left, top) = (x + QUIET_ZONE, y + QUIET_ZONE);
            match runs.last_mut() {
                Some(run) if run.top == top && run.left + run.length == left => run.length += 1,
                _ => runs.push(Run {
                    left,
                    top,
                    length: 1,
                }),
            }
        }
    }
    Some(Drawing {
        side: code.size() + 2 * QUIET_ZONE,
        runs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_starts_with_the_corners_that_readers_look_for() {
        let drawing = drawing("http://192.168.1.20:47800/#123456").unwrap_or_default();
        assert_eq!(drawing.side, 29 + 2 * QUIET_ZONE);
        let corner = |left| Run {
            left,
            top: QUIET_ZONE,
            length: 7,
        };
        let top: Vec<_> = drawing
            .runs
            .iter()
            .filter(|run| run.top == QUIET_ZONE)
            .collect();
        assert_eq!(top.first(), Some(&&corner(QUIET_ZONE)));
        assert_eq!(top.last(), Some(&&corner(QUIET_ZONE + 29 - 7)));
    }

    #[test]
    fn a_text_too_long_has_no_code() {
        assert_eq!(drawing(&"a".repeat(3000)), None);
    }
}
