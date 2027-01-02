//! The program draws the film that an application gives it.

use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Cursor};
use std::path::Path;
use std::ptr;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use bathynomos_player::film::{Opened, Order, Projector, Report};
use bathynomos_player::given;
use bathynomos_player::surfaces::{Picture, Pixels};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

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
    Picture {
        size: (u32, u32),
        light: u8,
        is_on_chip: bool,
    },
}

/// The light in the middle of a picture.
#[expect(unsafe_code)]
fn light(picture: &Picture) -> io::Result<u8> {
    let shape = picture.shape();
    let middle = |stride| shape.height as usize / 2 * stride + 4 * (shape.width as usize / 2);
    let buffer = match picture.pixels() {
        // SAFETY: it is within the picture, whose program draws elsewhere until it is dropped.
        Pixels::Memory(pixels) => unsafe {
            let pixel = pixels.add(middle(shape.stride()));
            assert_eq!(pixel.add(3).read(), u8::MAX, "the film is opaque");
            return Ok(pixel.read());
        },
        Pixels::Chip(buffer) => buffer,
    };
    let plane = buffer.layout.planes[0];
    assert_eq!(
        buffer.layout.modifier.unwrap_or_default(),
        0,
        "the lines do not follow each other in this chip"
    );
    let place = plane.offset as usize + middle(plane.pitch as usize);
    let length = plane.offset as usize + plane.pitch as usize * shape.height as usize;
    // SAFETY: the system chooses the place, and it is read within what is mapped only.
    unsafe {
        let file = &buffer.files[0];
        let start = mmap(
            ptr::null_mut(),
            length,
            ProtFlags::READ,
            MapFlags::SHARED,
            file,
            0,
        )?;
        let light = start.cast::<u8>().add(place).read();
        munmap(start, length)?;
        Ok(light)
    }
}

struct Viewer {
    projector: Projector,
    seen: Receiver<Seen>,
}

impl Viewer {
    fn new(chip: Option<&str>) -> io::Result<Self> {
        let (tell, seen) = mpsc::channel();
        let show = tell.clone();
        let program = Path::new(env!("CARGO_BIN_EXE_bathynomos-player-mpv"));
        // The test may have ended, each time.
        let projector = Projector::start(
            program,
            chip,
            move |report| drop(tell.send(Seen::Told(report))),
            move |picture| {
                let shape = picture.shape();
                let size = (shape.width, shape.height);
                if let Ok(light) = light(&picture) {
                    let is_on_chip = matches!(picture.pixels(), Pixels::Chip(_));
                    drop(show.send(Seen::Picture {
                        size,
                        light,
                        is_on_chip,
                    }));
                }
            },
        )?;
        Ok(Self { projector, seen })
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
            Seen::Picture { size, light, .. } => {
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
    draw_film(None)
}

/// `BATHYNOMOS_RENDER_NODE` is the path of that of a chip, which keeps its pictures line after
/// line, as the one that the kernel makes up with `vgem` does.
#[test]
#[ignore = "needs a chip"]
fn a_chip_draws_a_film_as_well() -> TestResult {
    draw_film(Some(&env::var("BATHYNOMOS_RENDER_NODE")?))
}

#[test]
fn without_the_chip_a_film_is_drawn_all_the_same() -> TestResult {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("film");
    fs::write(&path, film())?;
    let viewer = Viewer::new(Some("/dev/null"))?;
    viewer.projector.obey(Order::Fit(128, 72));
    viewer.projector.open(File::open(&path)?, Vec::new(), 5.0)?;
    viewer.shows((128, 72), at(5))
}

fn draw_film(chip: Option<&str>) -> TestResult {
    let directory = tempfile::tempdir()?;
    let paths = ["film", "words"].map(|it| directory.path().join(it));
    fs::write(&paths[0], film())?;
    fs::write(&paths[1], "1\n00:00:01,000 --> 00:00:02,000\nAhoy\n")?;
    let viewer = Viewer::new(chip)?;
    viewer.projector.obey(Order::Fit(128, 72));
    let files = (File::open(&paths[0])?, vec![(3, File::open(&paths[1])?)]);
    viewer.projector.open(files.0, files.1, 5.0)?;
    let opened = viewer.opened()?;
    assert!(opened.seekable && opened.voices.is_empty());
    let files: Vec<_> = opened.subtitles.iter().map(|it| it.file).collect();
    assert_eq!(files, [Some(3)]);
    let is_on_chip = viewer.until(|seen| match seen {
        Seen::Picture { is_on_chip, .. } => Some(is_on_chip),
        Seen::Told(_) => None,
    })?;
    assert_eq!(is_on_chip, chip.is_some());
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
fn what_is_no_film_fails() -> TestResult {
    let directory = tempfile::tempdir()?;
    let text = directory.path().join("text");
    fs::write(&text, "text, which no one can watch")?;
    let viewer = Viewer::new(None)?;
    viewer.projector.open(File::open(&text)?, Vec::new(), 0.0)?;
    viewer.until(|seen| matches!(seen, Seen::Told(Report::Failed)).then_some(()))
}

#[test]
fn a_channel_plays_as_it_comes() -> TestResult {
    let viewer = Viewer::new(None)?;
    viewer.projector.obey(Order::Fit(128, 72));
    let channel = given::pour(Cursor::new(film()))?;
    viewer.projector.open(channel, Vec::new(), 0.0)?;
    viewer.opened()?;
    viewer.projector.obey(Order::Play);
    viewer.shows((128, 72), at(2))?;
    // What was shown is kept.
    viewer.projector.obey(Order::Seek(0.5));
    viewer.shows((128, 72), at(0))
}
