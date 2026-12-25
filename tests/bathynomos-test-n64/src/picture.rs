//! The picture: how it is sent to the television, and the list that draws it.

use crate::{Game, PLAYERS, Television};

/// A colour as the picture shows it.
pub type Rgb = [u8; 3];

/// The width of the picture in pixels.
pub const WIDTH: u32 = 320;

/// The lines at the top and at the bottom, and the columns on each side, that a television hides,
/// and their colour, which no player may see.
pub const OVERSCAN_LINES: u32 = 8;
pub const OVERSCAN_COLUMNS: u32 = 9;
pub const OVERSCAN: Rgb = [0xFF, 0x00, 0xFF];

/// The colour bars, from left to right, each [`BAR_WIDTH`] pixels wide, and the first of them.
pub const BARS: [Rgb; 4] = [
    [0xFF, 0xFF, 0xFF],
    [0xFF, 0xFF, 0x00],
    [0x00, 0xFF, 0xFF],
    [0x00, 0x00, 0xFF],
];
pub const BAR_WIDTH: u32 = 32;
pub const BARS_AT: (u32, u32) = (32, 40);
pub const BARS_HEIGHT: u32 = 48;

/// A triangle under its longest side, which goes down to the right by one line for four pixels, so
/// that a picture drawn with more pixels shows steps that the console does not have.
pub const TRIANGLE: Rgb = [0xFF, 0x80, 0x00];
pub const TRIANGLE_AT: (u32, u32) = (192, 40);
pub const TRIANGLE_SIZE: (u32, u32) = (96, 24);

/// A rectangle whose blue goes up at each picture, and starts again from black.
pub const PULSE_AT: (u32, u32) = (192, 72);
pub const PULSE_SIZE: (u32, u32) = (96, 16);

/// The squares that show the buttons, a row for each controller, in the order in which it sends
/// them: A, B, Z, start, the directions of the cross (up, down, left, right), two that do not exist,
/// L, R, then the C buttons (up, down, left, right).
pub const BUTTONS_AT: (u32, u32) = (32, 112);
pub const BUTTON_PITCH: u32 = 16;
pub const PLAYER_PITCH: u32 = 16;
pub const BUTTON_SIZE: u32 = 12;
pub const RELEASED: Rgb = [0x00; 3];
pub const PRESSED: Rgb = [0xFF; 3];
pub const BUTTONS: u32 = 16;

/// The bit of a colour in the console's memory that says that the pixel is covered.
pub const COVERED: u32 = 1;

/// A colour in the console's memory: 5 bits for each part, then [`COVERED`].
pub const fn pixel([red, green, blue]: Rgb) -> u32 {
    const fn part(value: u8) -> u32 {
        value as u32 >> 3
    }
    part(red) << 11 | part(green) << 6 | part(blue) << 1 | COVERED
}

/// Two pixels, as a list gives the colour of a rectangle.
pub fn pixels(colour: Rgb) -> u32 {
    pixel(colour) * 0x0001_0001
}

/// A place in the picture, as a list gives it: in quarters of a pixel.
fn corner(x: u32, y: u32) -> u32 {
    ((x * 4) << 12) | (y * 4)
}

/// The list that draws a picture, in words.
pub struct List {
    pub words: Vec<u32>,
    /// The word of the background's colour, which the game fills in.
    pub background: usize,
    /// The word of the colour of the rectangle that changes.
    pub pulse: usize,
    /// The word of the colour of the first square; that of the next one is [`SQUARE_WORDS`] further.
    pub squares: usize,
}

/// The words of the list for one square.
pub const SQUARE_WORDS: usize = 6;

impl List {
    /// The list for `game`, drawn at the address `memory`.
    pub fn new(game: Game, memory: u32) -> Self {
        let fields = game.fields();
        let lines = game.drawn_lines();
        let mut list = Self {
            words: Vec::new(),
            background: 0,
            pulse: 0,
            squares: 0,
        };
        // The colours of 16 bits go to the picture, of which nothing is cut.
        list.command(0x3F, 0x0010_0000 | (WIDTH - 1), memory);
        list.command(0x2D, 0, corner(WIDTH, lines));
        list.command(0x2F, 0x0030_0000, 0); // whole rectangles
        list.rectangle(pixels(OVERSCAN), (0, 0), (WIDTH, lines));
        list.background = list.words.len() + 3;
        list.rectangle(
            0,
            (OVERSCAN_COLUMNS, OVERSCAN_LINES * fields),
            (
                WIDTH - 2 * OVERSCAN_COLUMNS,
                lines - 2 * OVERSCAN_LINES * fields,
            ),
        );
        let (x, y) = BARS_AT;
        for (bar, colour) in (0..).zip(BARS) {
            list.rectangle(
                pixels(colour),
                (x + bar * BAR_WIDTH, y * fields),
                (BAR_WIDTH, BARS_HEIGHT * fields),
            );
        }
        list.pulse = list.words.len() + 3;
        let ((x, y), (width, height)) = (PULSE_AT, PULSE_SIZE);
        list.rectangle(0, (x, y * fields), (width, height * fields));
        list.squares = list.words.len() + 3;
        let (x, y) = BUTTONS_AT;
        for player in 0..PLAYERS as u32 {
            for button in 0..BUTTONS {
                list.rectangle(
                    0,
                    (
                        x + button * BUTTON_PITCH,
                        (y + player * PLAYER_PITCH) * fields,
                    ),
                    (BUTTON_SIZE, BUTTON_SIZE * fields),
                );
            }
        }
        list.triangle(fields);
        list.command(0x29, 0, 0); // tell when all is drawn
        list
    }

    fn command(&mut self, number: u32, high: u32, low: u32) {
        self.words.extend([(0xC0 | number) << 24 | high, low]);
    }

    /// A rectangle, in [`SQUARE_WORDS`] words, of which the fourth is the colour of two pixels.
    fn rectangle(&mut self, colour: u32, (x, y): (u32, u32), (width, height): (u32, u32)) {
        self.command(0x27, 0, 0); // what was drawn before keeps its colour
        self.command(0x37, 0, colour);
        self.command(0x36, corner(x + width - 1, y + height - 1), corner(x, y));
    }

    fn triangle(&mut self, fields: u32) {
        let [red, green, blue] = TRIANGLE.map(u32::from);
        let (left, top) = TRIANGLE_AT;
        let (width, height) = TRIANGLE_SIZE;
        let (top, height) = (top * fields, height * fields);
        self.command(0x27, 0, 0);
        self.command(0x2F, 0x0000_00F0, 0); // pixel by pixel, without dithering
        self.command(0x3A, 0, red << 24 | green << 16 | blue << 8 | 0xFF);
        // Each pixel takes that colour: nothing times nothing, plus it.
        self.command(0x3C, 0x00FF_FFFF, 0xFFFD_F6FB);
        let bottom = (top + height) * 4;
        // Its left side is the one that goes from the top to the bottom.
        self.words
            .extend([0x0880_0000 | bottom, bottom << 16 | (top * 4)]);
        for (x, slope) in [(left + width, 0), (left, 0), (left, (width << 16) / height)] {
            self.words.extend([x << 16, slope]);
        }
    }
}

/// The registers of the video interface, in order.
pub fn video(game: Game, memory: u32) -> [u32; 14] {
    let (burst, half_lines, line, leap, columns, first, colour_burst) = match game.television {
        Television::Ntsc => (
            0x03E5_2239,
            0x20D,
            0x0000_0C15,
            0x0C15_0C15,
            0x006C_02EC,
            0x22,
            0x000E_0204,
        ),
        Television::Pal => (
            0x0404_233A,
            0x271,
            0x0015_0C69,
            0x0C6F_0C6E,
            0x0080_0300,
            0x2C,
            0x0009_026B,
        ),
    };
    let last = first + game.television.lines() * 2;
    // Colours of 16 bits, neither smoothed nor corrected.
    let control = 0x0000_3302 | if game.interlaced { 0x40 } else { 0 };
    // A field has a half line more than the other when they are interlaced.
    let half_lines = half_lines - u32::from(game.interlaced);
    [
        control,
        memory,
        WIDTH * game.fields(),
        0x0000_0002, // the interrupt comes before the first line
        0,
        burst,
        half_lines,
        line,
        leap,
        columns,
        first << 16 | last,
        colour_burst,
        0x0000_0200, // half a pixel for each of the television's
        0x0000_0400, // a line for each of its lines
    ]
}
