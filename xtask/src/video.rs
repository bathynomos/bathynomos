//! The videos that the test app plays: frames of one colour each, so that a picture tells which
//! one was played through to its last frame.

pub type Video = [[u8; 3]; 3];

/// The one of the server of the harness.
pub const SERVER: Video = [[0, 0xff, 0], [0xff, 0, 0xff], [0, 0, 0xff]];
/// The one of the USB drive of the app.
pub const DRIVE: Video = [[0, 0xff, 0], [0xff, 0, 0xff], [0xff, 0, 0]];
/// Its file on that drive.
pub const DRIVE_FILE: &str = "drive.video";

/// What the app reads: the colour of each frame, in hexadecimal.
pub fn written(video: Video) -> String {
    video
        .map(|[red, green, blue]| format!("{red:02x}{green:02x}{blue:02x}"))
        .join(" ")
}
