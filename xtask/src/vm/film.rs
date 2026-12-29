//! What the outputs show while the console starts and powers off, picture by picture.
//!
//! The film is taken on a QMP connection of its own. What shows for less time than a round
//! of the outputs takes can be missed. What the firmware and the kernel show before
//! BathynomOS's first picture is kept, not checked: a compositor that starts with black cannot
//! be told from them.
//!
//! The driver of QEMU's standard VGA card copies each picture into the card's memory, first
//! line first. A picture taken during the copy, known by the next one, is not checked as one
//! that BathynomOS drew: it only tells what the card showed before.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle, sleep};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::json;

use super::output::{Output, lit_by_shell};
use super::picture::{Picture, Shown};
use super::qemu;
use super::qmp::{self, Qmp};

const INTERVAL: Duration = Duration::from_millis(20);

/// Longest time that QEMU takes to open its sockets.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The film of an output that the shell lights.
struct Reel {
    output: Output,
    /// The output's place on the GPU.
    head: usize,
    /// The picture of the last frame.
    last: Option<Picture>,
    /// The picture of the frame before it.
    before: Option<Picture>,
    frames: Vec<Frame>,
}

impl Reel {
    /// Adds the frame of `picture`, which differs from the last one. If the last one was taken
    /// while the card received `picture`, its frame counts for what the card showed before.
    fn push(&mut self, picture: Picture, powering_off: bool, path: PathBuf) {
        if let Some(last) = self.last.take() {
            let is_torn = |before| last.is_torn_between(before, &picture);
            if self.before.as_ref().is_some_and(is_torn) {
                self.frames.pop();
            } else {
                if let Some(frame) = self.frames.last_mut() {
                    match last.shown_under(&picture) {
                        Some(Shown::Nothing) => frame.shown = Shown::Nothing,
                        // A step of a fade that no picture shows whole.
                        Some(Shown::Dimmed) if frame.shown == Shown::Other => {
                            frame.shown = Shown::Dimmed;
                        }
                        _ => {}
                    }
                }
                self.before = Some(last);
            }
        }
        self.frames.push(Frame {
            shown: picture.shown(),
            powering_off,
            path,
        });
        self.last = Some(picture);
    }
}

/// A picture unlike the one before it.
struct Frame {
    shown: Shown,
    /// Whether the power key was held, or about to be.
    powering_off: bool,
    path: PathBuf,
}

/// The film being taken.
pub struct Film {
    powering_off: Arc<AtomicBool>,
    camera: JoinHandle<Result<Vec<Reel>>>,
}

impl Film {
    /// Films into the new directory `dir`, from when QEMU listens on `socket` until it ends.
    pub fn start(socket: PathBuf, outputs: &[Output], dir: PathBuf) -> Result<Self> {
        fs::create_dir(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
        let powering_off = Arc::new(AtomicBool::new(false));
        let reels = outputs
            .iter()
            .enumerate()
            .filter(|(_, output)| lit_by_shell(outputs, output))
            .map(|(head, output)| Reel {
                output: output.clone(),
                head,
                last: None,
                before: None,
                frames: Vec::new(),
            })
            .collect();
        let held = powering_off.clone();
        let camera = thread::spawn(move || {
            let dump = dir.with_extension("ppm");
            let filmed = film(connect(&socket)?, reels, &dir, &dump, &held);
            // There is none if QEMU ended before the first picture.
            let _ = fs::remove_file(&dump);
            filmed
        });
        Ok(Self {
            powering_off,
            camera,
        })
    }

    /// The power key is about to be held.
    pub fn power_off(&self) {
        self.powering_off.store(true, Ordering::SeqCst);
    }

    /// Once QEMU has ended, fails unless the film shows a start and a power-off without a
    /// seam. `emulated` tells that QEMU emulates the processor.
    pub fn check(self, emulated: bool) -> Result<()> {
        let reels = self
            .camera
            .join()
            .map_err(|_| anyhow!("the camera panicked"))?
            .context("the outputs could not be filmed")?;
        for reel in reels {
            check(&reel.frames, emulated)
                .with_context(|| format!("the film of {}", reel.output.connector))?;
        }
        Ok(())
    }
}

fn connect(socket: &Path) -> Result<Qmp> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        match Qmp::connect(socket) {
            Err(_) if Instant::now() < deadline => sleep(INTERVAL),
            connected => return connected,
        }
    }
}

fn film(
    mut qmp: Qmp,
    mut reels: Vec<Reel>,
    dir: &Path,
    dump: &Path,
    powering_off: &AtomicBool,
) -> Result<Vec<Reel>> {
    let started = Instant::now();
    loop {
        for reel in &mut reels {
            let powering_off = powering_off.load(Ordering::SeqCst);
            let arguments = json!({
                "filename": dump.display().to_string(),
                "device": qemu::GPU_ID,
                "head": reel.head,
            });
            match qmp.execute("screendump", Some(arguments)) {
                Err(err) if powering_off && qmp::is_closed(&err) => return Ok(reels),
                result => result?,
            };
            let picture = Picture::read_ppm(dump, &reel.output)
                .with_context(|| format!("failed to read {}", dump.display()))?;
            if reel
                .last
                .as_ref()
                .is_some_and(|last| picture.looks_like(last))
            {
                continue;
            }
            let path = dir.join(format!(
                "{}-{:06}ms.png",
                reel.output.connector,
                started.elapsed().as_millis()
            ));
            File::create(&path)
                .map_err(Into::into)
                .and_then(|file| picture.write_png(BufWriter::new(file)))
                .with_context(|| format!("failed to write {}", path.display()))?;
            reel.push(picture, powering_off, path);
        }
        sleep(INTERVAL);
    }
}

/// Checks the film of one output.
///
/// The firmware and the kernel show what they like. BathynomOS's first picture is the
/// compositor's background; then come the boot scene, unless the first screen is ready
/// before it, and screens. Once the power key is held, it shows screens, which darken
/// behind the power menu until the console turns off, then the boot scene, whose logo
/// goes, then nothing. It goes in 0.65 s, in which an emulated processor may
/// draw no picture: the scene then shows without it, as the background.
fn check(frames: &[Frame], emulated: bool) -> Result<()> {
    let first = frames
        .iter()
        .position(|frame| !matches!(frame.shown, Shown::Nothing | Shown::Other))
        .context("BathynomOS never shows")?;
    ensure!(
        frames[first].shown == Shown::Background,
        "{:?} shows before the compositor's background, see {}",
        frames[first].shown,
        frames[first].path.display()
    );
    let (start, end): (Vec<_>, Vec<_>) = frames[first..]
        .iter()
        .partition(|frame| !frame.powering_off);
    in_order(
        &start,
        &[Shown::Background, Shown::BootScene, Shown::Screen],
    )
    .context("at the start")?;
    ensure!(
        start
            .last()
            .is_some_and(|frame| frame.shown == Shown::Screen),
        "no screen shows at the end of the start"
    );
    in_order(
        &end,
        &[
            Shown::Screen,
            Shown::Dimmed,
            Shown::Screen,
            Shown::BootScene,
            Shown::Background,
            Shown::Nothing,
        ],
    )
    .context("at the power-off")?;
    ensure!(
        end.iter()
            .any(|frame| frame.shown == Shown::BootScene
                || emulated && frame.shown == Shown::Background),
        "the boot scene does not show at the power-off"
    );
    Ok(())
}

/// Fails unless `frames` show only the contents of `order`, in that order.
fn in_order(frames: &[&Frame], order: &[Shown]) -> Result<()> {
    let mut reached = 0;
    for frame in frames {
        match order[reached..]
            .iter()
            .position(|&shown| shown == frame.shown)
        {
            Some(ahead) => reached += ahead,
            None => bail!(
                "{:?} shows after {:?}, see {}",
                frame.shown,
                order[reached],
                frame.path.display()
            ),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    use super::*;
    use crate::vm::output::parse;

    /// Whether the film of `start`, then of `end` with the power key held, passes.
    fn passes(start: &[Shown], end: &[Shown]) -> bool {
        passes_on(false, start, end)
    }

    fn passes_on(emulated: bool, start: &[Shown], end: &[Shown]) -> bool {
        let frame = |powering_off| {
            move |&shown: &Shown| Frame {
                shown,
                powering_off,
                path: PathBuf::new(),
            }
        };
        let frames: Vec<Frame> = start
            .iter()
            .map(frame(false))
            .chain(end.iter().map(frame(true)))
            .collect();
        check(&frames, emulated).is_ok()
    }

    /// Films a machine whose QEMU ends before the first picture.
    fn film_the_end(powering_off: bool) -> Result<Vec<Reel>> {
        let (client, mut server) = UnixStream::pair()?;
        writeln!(server, r#"{{"QMP": {{}}}}"#)?;
        writeln!(server, r#"{{"return": {{}}}}"#)?;
        let qmp = Qmp::handshake(client)?;
        drop(server);
        let reel = Reel {
            output: parse("Virtual-1=1920x1080"),
            head: 0,
            last: None,
            before: None,
            frames: Vec::new(),
        };
        let dir = Path::new("film");
        let dump = Path::new("film.ppm");
        film(qmp, vec![reel], dir, dump, &AtomicBool::new(powering_off))
    }

    #[test]
    fn the_film_ends_with_qemu_only_once_the_power_key_is_held() {
        assert!(film_the_end(true).is_ok());
        assert!(film_the_end(false).is_err());
    }

    /// What the frames of a film show, from the colours of the four bands of its pictures.
    fn filmed<const BANDS: usize>(pictures: &[[[u8; 3]; BANDS]]) -> Result<Vec<Shown>> {
        let dir = tempfile::tempdir()?;
        let dump = dir.path().join("dump.ppm");
        let output = parse("Virtual-1=1920x1080");
        let mut reel = Reel {
            output: output.clone(),
            head: 0,
            last: None,
            before: None,
            frames: Vec::new(),
        };
        for bands in pictures {
            let lines = bands.map(|colour| [colour; 25]);
            let pixels = lines.as_flattened().as_flattened();
            fs::write(
                &dump,
                [format!("P6\n1 {}\n255\n", 25 * BANDS).as_bytes(), pixels].concat(),
            )?;
            reel.push(Picture::read_ppm(&dump, &output)?, false, PathBuf::new());
        }
        Ok(reel.frames.iter().map(|frame| frame.shown).collect())
    }

    #[test]
    fn a_picture_taken_during_a_copy_tells_what_was_before() -> Result<()> {
        use Shown::{Background, Nothing, Other, Screen};
        const GROUND: [u8; 3] = [0x10, 0x11, 0x13];
        const BLACK: [u8; 3] = [0; 3];
        const TEXT: [u8; 3] = [0xff; 3];
        let console = [TEXT; 4];
        let background = [GROUND; 4];
        let screen = [GROUND, GROUND, GROUND, TEXT];
        let other = [GROUND, TEXT, TEXT, GROUND];
        let over_black = [GROUND, BLACK, BLACK, BLACK];
        let over_screen = [GROUND, TEXT, GROUND, TEXT];
        for (pictures, shown) in [
            (
                &[console, over_black, background][..],
                &[Other, Nothing, Background][..],
            ),
            (
                &[screen, over_black, background],
                &[Screen, Nothing, Background],
            ),
            (&[screen, over_screen, other], &[Screen, Screen]),
            (&[screen, background, other], &[Screen, Background, Screen]),
            (&[screen, [BLACK; 4], other], &[Screen, Nothing, Screen]),
        ] {
            assert_eq!(filmed(pictures)?, shown, "{pictures:?}");
        }
        Ok(())
    }

    #[test]
    fn a_picture_taken_during_a_fade_counts_for_what_is_under_the_copy() -> Result<()> {
        use Shown::{Background, Dimmed, Other, Screen};
        const GROUND: [u8; 3] = [0x10, 0x11, 0x13];
        const TEXT: [u8; 3] = [0xff; 3];
        let step = |veil, menu| [veil, veil, menu, veil, veil];
        let first = step([0x07, 0x07, 0x08], [0x22, 0x24, 0x28]);
        let mut torn = step([0x0a, 0x0a, 0x0b], [0x1b, 0x1d, 0x20]);
        torn[0] = GROUND;
        let background = [GROUND; 5];
        assert_eq!(
            filmed(&[first, torn, background])?,
            [Dimmed, Dimmed, Background]
        );
        // Nothing tells that a picture which could be a screen is torn.
        torn[1] = GROUND;
        assert_eq!(
            filmed(&[first, torn, background])?,
            [Dimmed, Screen, Background]
        );
        let flash = [GROUND, TEXT, TEXT, TEXT, TEXT];
        assert_eq!(
            filmed(&[first, flash, background])?,
            [Dimmed, Other, Background]
        );
        Ok(())
    }

    #[test]
    fn a_film_without_a_seam_passes() {
        use Shown::{Background, BootScene, Dimmed, Nothing, Other, Screen};
        let start = [Other, Nothing, Background, BootScene, Screen, Screen];
        let end = [
            Screen, Dimmed, Dimmed, Screen, BootScene, Background, Nothing,
        ];
        assert!(passes(&start, &end));
        assert!(passes(&[Background, Screen], &end));
        assert!(passes(&start, &[Screen, BootScene, Nothing]));
        assert!(passes(&start, &[BootScene]));
    }

    #[test]
    fn an_emulated_machine_may_miss_the_logo_that_goes() {
        use Shown::{Background, BootScene, Nothing, Screen};
        let start = [Background, BootScene, Screen];
        for (end, passes) in [
            (&[Screen, BootScene, Nothing][..], true),
            (&[Screen, Background, Nothing], true),
            (&[Screen, Nothing], false),
        ] {
            assert_eq!(passes_on(true, &start, end), passes, "{end:?}");
        }
    }

    #[test]
    fn a_seam_fails() {
        use Shown::{Background, BootScene, Dimmed, Nothing, Other, Screen};
        let start = [Background, BootScene, Screen];
        let end = [Screen, BootScene, Nothing];
        for start in [
            &[][..],
            &[Other],
            &[Screen],
            &[Screen, Background, Screen],
            &[Nothing, BootScene, Nothing, Background, Screen],
            &[Background, BootScene],
            &[Background, Nothing, Screen],
            &[Background, Screen, BootScene, Screen],
            &[Background, Other, Screen],
            &[Background, BootScene, Other, Screen],
            &[Background, BootScene, Background, Screen],
            &[Background, Dimmed, Screen],
        ] {
            assert!(!passes(start, &end), "{start:?}");
        }
        for end in [
            &[][..],
            &[Nothing],
            &[Screen, Nothing, BootScene],
            &[Screen, Other, BootScene],
            &[BootScene, Other],
            &[BootScene, Screen],
            &[BootScene, Nothing, Screen],
            &[BootScene, Background, BootScene],
            &[Screen, Background, Nothing],
            &[Background, BootScene],
            &[Screen, Dimmed, BootScene, Dimmed],
        ] {
            assert!(!passes(&start, end), "{end:?}");
        }
    }
}
