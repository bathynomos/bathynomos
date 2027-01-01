//! The program draws the film that an application gives it.

use std::error::Error;
use std::fs::{self, File};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use bathynomos_player::film::{Opened, Order, Projector, Report};
use bathynomos_player::surfaces::Picture;

type TestResult = Result<(), Box<dyn Error>>;

const PATIENCE: Duration = Duration::from_secs(20);
const WIDTH: usize = 64;
const HEIGHT: usize = 36;
const SECONDS: u8 = 20;

/// Ten pictures a second. Each second is brighter than the one before.
fn film() -> Vec<u8> {
    let mut film = format!("YUV4MPEG2 W{WIDTH} H{HEIGHT} F10:1 Ip A1:1 C420jpeg\n").into_bytes();
    for second in 0..SECONDS {
        for _ in 0..10 {
            film.extend(b"FRAME\n");
            film.resize(film.len() + WIDTH * HEIGHT, 20 + second * 10);
            film.resize(film.len() + WIDTH * HEIGHT / 2, 128);
        }
    }
    film
}

enum Seen {
    Told(Report),
    Picture { size: (u32, u32), light: u8 },
}

/// The light in the middle of a picture.
#[expect(unsafe_code)]
fn light(picture: &Picture) -> u8 {
    let shape = picture.shape();
    let line = shape.height as usize / 2 * shape.stride();
    // SAFETY: it is within the picture, whose program draws elsewhere until it is dropped.
    unsafe {
        picture
            .pixels()
            .add(line + 4 * (shape.width as usize / 2))
            .read()
    }
}

struct Viewer {
    projector: Projector,
    seen: Receiver<Seen>,
}

impl Viewer {
    fn new() -> Self {
        let (tell, seen) = mpsc::channel();
        let show = tell.clone();
        let program = Path::new(env!("CARGO_BIN_EXE_bathynomos-player-mpv"));
        // The test may have ended, each time.
        let projector = Projector::new(
            program,
            move |report| drop(tell.send(Seen::Told(report))),
            move |picture| {
                let shape = picture.shape();
                let size = (shape.width, shape.height);
                let light = light(&picture);
                drop(show.send(Seen::Picture { size, light }));
            },
        );
        Self { projector, seen }
    }

    /// Waits until this finds what it looks for.
    fn until<T>(&self, mut find: impl FnMut(Seen) -> Option<T>) -> Result<T, Box<dyn Error>> {
        loop {
            if let Some(found) = find(self.seen.recv_timeout(PATIENCE)?) {
                return Ok(found);
            }
        }
    }

    fn opened(&self) -> Result<Opened, Box<dyn Error>> {
        self.until(|seen| match seen {
            Seen::Told(Report::Opened(opened)) => Some(opened),
            _ => None,
        })
    }

    /// Waits for a picture of this size and about as light.
    fn shows(&self, wanted: (u32, u32), as_light: u8) -> TestResult {
        self.until(|seen| match seen {
            Seen::Picture { size, light } => {
                (size == wanted && light.abs_diff(as_light) < 6).then_some(())
            }
            Seen::Told(_) => None,
        })
    }
}

/// How light this second of the film is, once it is shown: black is 16 in a film, and white
/// 235.
fn at(second: u8) -> u8 {
    let light = f32::from(4 + second * 10) * 255.0 / 219.0;
    light as u8
}

#[test]
fn a_film_is_drawn_at_any_size_and_any_place() -> TestResult {
    let directory = tempfile::tempdir()?;
    let paths = ["film", "words"].map(|it| directory.path().join(it));
    fs::write(&paths[0], film())?;
    fs::write(&paths[1], "1\n00:00:01,000 --> 00:00:02,000\nAhoy\n")?;
    let mut viewer = Viewer::new();
    viewer.projector.obey(Order::Fit(128, 72));
    let files = (File::open(&paths[0])?, vec![File::open(&paths[1])?]);
    viewer.projector.open(files.0, files.1, 5.0)?;
    let opened = viewer.opened()?;
    assert!(opened.seekable && opened.voices.is_empty());
    let files: Vec<_> = opened.subtitles.iter().map(|it| it.file).collect();
    assert_eq!(files, [Some(0)]);
    viewer.shows((128, 72), at(5))?;
    // It is paused, and drawn again all the same.
    viewer.projector.obey(Order::Fit(200, 100));
    viewer.shows((200, 100), at(5))?;
    viewer.projector.obey(Order::Seek(18.0));
    viewer.shows((200, 100), at(18))?;
    viewer.projector.obey(Order::Play);
    viewer.shows((200, 100), at(19))?;
    viewer.until(|seen| matches!(seen, Seen::Told(Report::Ended)).then_some(()))
}

#[test]
fn what_is_no_film_fails_and_the_next_one_plays() -> TestResult {
    let directory = tempfile::tempdir()?;
    let paths = ["text", "film"].map(|it| directory.path().join(it));
    fs::write(&paths[0], "text, which no one can watch")?;
    fs::write(&paths[1], film())?;
    let mut viewer = Viewer::new();
    viewer.projector.obey(Order::Fit(64, 36));
    viewer
        .projector
        .open(File::open(&paths[0])?, Vec::new(), 0.0)?;
    viewer.until(|seen| matches!(seen, Seen::Told(Report::Failed)).then_some(()))?;
    viewer
        .projector
        .open(File::open(&paths[1])?, Vec::new(), 2.0)?;
    viewer.shows((64, 36), at(2))
}
