//! The engine with a real Sunshine, on the real compositor: what the player sees of a game of
//! a computer, from its start to its end.
//!
//! They need `sunshine` installed, a display for it, `bathynomos-compositor` built, and the built
//! libraries in `BATHYNOMOS_LIBRARIES_DIR`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use bathynomos_gamestream::computer::Computer as Kept;
use bathynomos_gamestream::host::Host;
use bathynomos_gamestream::library::{FILE, Library};
use bathynomos_gamestream::pairing;
use bathynomos_test_engine::harness::{Frame, Game, OUTPUT_SIZE, Session};
use bathynomos_test_pipewire::{dominant_frequency, rms};
use bathynomos_test_sunshine::{Computer, TONE};
use rustix::process::Signal;
use tempfile::TempDir;

const RED: [u8; 3] = [0xc0, 0x30, 0x20];
const GREEN: [u8; 3] = [0x20, 0xa0, 0x40];
const BLACK: [u8; 3] = [0; 3];

/// Held by a test that looks at the screen of its computer: all of them have the same.
static SCREEN: Mutex<()> = Mutex::new(());

/// Longest time that `Pause()` and `Resume()` may take: that of the shell.
const ANSWER: Duration = Duration::from_secs(2);
/// Longest time that `Quit()` may take.
const QUIT: Duration = Duration::from_secs(10);
/// Longest time before the sound of a game is heard.
const SOUND: Duration = Duration::from_secs(10);

const ENDED: i32 = 0;
const CONTENT: i32 = 2;
const UNREACHABLE: i32 = 9;
const NOT_PAIRED: i32 = 10;
const NOT_SHOWN: i32 = 11;
const LOST: i32 = 12;
const CLOSED_MEANWHILE: i32 = 13;
const OTHER_GAME: i32 = 14;

fn libraries() -> Result<PathBuf> {
    let directory =
        std::env::var_os("BATHYNOMOS_LIBRARIES_DIR").context("BATHYNOMOS_LIBRARIES_DIR")?;
    Ok(directory.into())
}

/// A console, and the computer that it is paired with.
struct Console {
    session: Session,
    computer: Computer,
    kept: TempDir,
    library: Arc<Library>,
}

impl Console {
    fn paired_with(name: &'static str, port: u16) -> Result<Self> {
        Self::paired(Computer::start(name, port)?)
    }

    fn paired(computer: Computer) -> Result<Self> {
        let session = Session::start()?;
        let library = Arc::new(Library::load(&libraries()?.join(FILE))?);
        let kept = tempfile::tempdir()?;
        let address = computer.address().parse()?;
        thread::scope(|scope| -> Result<()> {
            let (show, shown) = mpsc::channel::<String>();
            let computer = &computer;
            let player = scope.spawn(move || computer.type_digits(&shown.recv()?));
            pairing::pair(&library, address, "Living room", kept.path(), |digits| {
                // The player waits for them until the pairing ends.
                let _ = show.send(digits.to_owned());
                Ok(())
            })?;
            player.join().ok().context("the player panicked")?
        })?;
        Ok(Self {
            session,
            computer,
            kept,
            library,
        })
    }

    fn number(&self, title: &str) -> Result<u32> {
        self.ask(|host| {
            let games = host.games()?;
            let game = games.iter().find(|game| game.title == title);
            Ok(game.context("not listed")?.number)
        })
    }

    fn open(&self) -> Result<Option<u32>> {
        self.ask(|host| Ok(host.info()?.open))
    }

    fn close(&self, number: u32) -> Result<()> {
        self.ask(|host| Ok(host.close(number)?))
    }

    fn ask<T>(&self, question: impl FnOnce(&Host<'_>) -> Result<T>) -> Result<T> {
        let kept = Kept::load(self.kept.path())?;
        question(&Host::new(&self.library, &kept)?)
    }

    fn play(&self, title: &str) -> Result<Game> {
        self.play_content(&format!(
            "computer = \"a1\"\nnumber = {}\ntitle = \"{title}\"\n",
            self.number(title)?
        ))
    }

    fn play_content(&self, content: &str) -> Result<Game> {
        self.session.start_engine("remote", |directory| {
            let path = directory.join("game.toml");
            fs::write(&path, content)?;
            let mut command = Command::new(env!("CARGO_BIN_EXE_bathynomos-remote"));
            command
                .arg("--computer")
                .arg(self.kept.path())
                .args(["--vibration", "true", "--libraries"])
                .arg(libraries()?)
                .arg("--content")
                .arg(path)
                .env("BATHYNOMOS_GAME", "game")
                .env_remove("CACHE_DIRECTORY");
            Ok(command)
        })
    }

    fn paint(&self, [red, green, blue]: [u8; 3]) -> Result<()> {
        self.computer
            .paint(&format!("#{red:02x}{green:02x}{blue:02x}"))
    }

    /// Waits until the console shows what the computer does.
    fn sees(&self, game: &Game, colour: [u8; 3]) -> Result<()> {
        self.session
            .capture_until(|frame| shows(frame, colour))
            .map(drop)
            .with_context(|| format!("{colour:?} was never seen; log:\n{}", game.log()))
    }

    /// Lets the stream get under way: Sunshine hangs when one ends as it begins.
    fn settle() {
        thread::sleep(Duration::from_secs(2));
    }

    /// Waits until the console plays a tone, and checks it.
    fn hears(&self, game: &Game, pitch: u32) -> Result<()> {
        let start = Instant::now();
        while !self.records()?.iter().any(|sample| sample.abs() > 0.1) {
            ensure!(
                start.elapsed() < SOUND,
                "nothing is heard; log:\n{}",
                game.log()
            );
        }
        let heard = self.records()?;
        ensure!(rms(&heard) > 0.1, "it is too low: {}", rms(&heard));
        let frequency = dominant_frequency(&heard, pitch - 200, pitch + 200);
        let frequency = frequency.context("not a tone")?;
        // What a loaded machine leaves out moves it a little.
        ensure!(frequency.abs_diff(pitch) <= 20, "it is of {frequency} Hz");
        Ok(())
    }

    /// Half a second of what the console plays now.
    fn records(&self) -> Result<Vec<f32>> {
        let directory = tempfile::tempdir_in(self.session.dir())?;
        let path = directory.path().join("sound.wav");
        let recording = self.session.audio().record(&path)?;
        thread::sleep(Duration::from_millis(500));
        let recording = recording.stop()?;
        Ok(recording.window(Duration::ZERO, recording.duration()))
    }
}

/// Whether a frame has the picture of the computer, all of one colour but for its pointer,
/// between black bars.
fn shows(frame: &Frame, colour: [u8; 3]) -> bool {
    let (width, height) = OUTPUT_SIZE;
    let is = |x, y, colour: [u8; 3]| {
        let pixel = frame.pixel(x, y);
        pixel
            .iter()
            .zip(colour)
            .all(|(&is, was)| is.abs_diff(was) <= 6)
    };
    is(width / 4, height / 4, colour)
        && is(width - 5, height - 45, colour)
        && is(width / 2, 5, BLACK)
        && is(width / 2, height - 5, BLACK)
}

/// Checks that `action` does not keep the shell waiting for longer than `limit`.
fn within<T>(limit: Duration, action: impl FnOnce() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    let done = action()?;
    ensure!(start.elapsed() < limit, "took {:?}", start.elapsed());
    Ok(done)
}

#[test]
fn a_game_is_left_found_again_and_closed_for_good() -> Result<()> {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let console = Console::paired_with("Played", 30_000)?;
    let tower = console.number("Tower & Sons")?;
    console.paint(RED)?;
    let mut game = console.play("Tower & Sons")?;
    let client = game.connect()?;
    console.sees(&game, RED)?;
    Console::settle();
    assert_eq!(client.state()?, "running");
    assert_eq!(console.open()?, Some(tower));

    within(ANSWER, || client.pause())?;
    assert_eq!(client.state()?, "paused");
    assert_eq!(console.open()?, Some(tower), "home closed the game");
    console.paint(GREEN)?;
    console.sees(&game, RED).context("the last picture stays")?;

    within(ANSWER, || client.resume())?;
    console.sees(&game, GREEN)?;
    Console::settle();
    assert_eq!(client.state()?, "running");

    assert!(
        within(QUIT, || client.quit())?,
        "the game may still be open"
    );
    assert_eq!(console.open()?, None);
    game.signal(Signal::TERM)?;
    assert_eq!(game.exit_code()?, ENDED);
    Ok(())
}

#[test]
fn a_game_is_heard_and_heard_again_after_home() -> Result<()> {
    let console = Console::paired(Computer::start_with_sound("Heard", 30_500)?)?;
    let game = console.play("Tower & Sons")?;
    let client = game.connect()?;
    console.hears(&game, TONE)?;
    client.pause()?;
    client.resume()?;
    console.hears(&game, TONE)
}

#[test]
fn a_game_whose_unit_stops_stays_open_and_is_found_by_its_title() -> Result<()> {
    let console = Console::paired_with("Stopped", 31_000)?;
    let tower = console.number("Tower & Sons")?;
    let mut game = console.play("Tower & Sons")?;
    game.connect()?;
    Console::settle();
    game.signal(Signal::TERM)?;
    assert_eq!(game.exit_code()?, ENDED);
    assert_eq!(console.open()?, Some(tower));

    let mut other = console.play("Short")?;
    assert_eq!(other.wait_own_exit()?.code(), Some(OTHER_GAME));

    // The player changed its cover since it was added.
    let game = "computer = \"a1\"\nnumber = 1\ntitle = \"Tower & Sons\"\n";
    let mut game = console.play_content(game)?;
    let client = game.connect()?;
    assert_eq!(console.open()?, Some(tower));

    Console::settle();
    // Someone closes it at the computer while the player is home.
    client.pause()?;
    console.close(tower)?;
    client.resume()?;
    assert_eq!(game.wait_own_exit()?.code(), Some(CLOSED_MEANWHILE));
    Ok(())
}

#[test]
fn a_game_that_ends_by_itself_ends_the_engine() -> Result<()> {
    let console = Console::paired_with("Ending", 32_000)?;
    let mut game = console.play("Short")?;
    let _client = game.connect()?;
    assert_eq!(game.wait_own_exit()?.code(), Some(ENDED));
    assert_eq!(console.open()?, None);
    Ok(())
}

#[test]
fn a_computer_that_is_lost_is_waited_for_ten_seconds() -> Result<()> {
    let mut console = Console::paired_with("Lost", 29_000)?;
    let mut game = console.play("Tower & Sons")?;
    let client = game.connect()?;
    console.computer.stop()?;
    // The library tells that the computer is silent after ten seconds of its own.
    assert_eq!(game.wait_own_exit()?.code(), Some(LOST));
    drop(client);

    let mut game = console.play_content("computer = \"a1\"\nnumber = 1\ntitle = \"Any\"\n")?;
    assert_eq!(game.wait_own_exit()?.code(), Some(UNREACHABLE));
    Ok(())
}

#[test]
fn a_computer_that_comes_back_in_time_shows_the_game_again() -> Result<()> {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let console = Console::paired_with("Silent", 27_000)?;
    let game = console.play("Tower & Sons")?;
    let client = game.connect()?;
    console.computer.signal(Signal::STOP)?;
    game.wait_log("the link ended")?;
    console.computer.signal(Signal::CONT)?;
    game.wait_log("the link is back")?;
    Console::settle();

    // Home does not wait for a computer that says nothing while the game is opened again.
    client.pause()?;
    console.computer.signal(Signal::STOP)?;
    client.resume()?;
    thread::sleep(Duration::from_secs(1));
    within(ANSWER, || client.pause())?;
    console.computer.signal(Signal::CONT)?;
    console.paint(GREEN)?;
    client.resume()?;
    console.sees(&game, GREEN)
}

#[test]
fn a_game_that_cannot_start_says_why() -> Result<()> {
    let console = Console::paired_with("Refusing", 28_000)?;
    let mut game = console.play_content("computer = \"a1\"\nnumber = 1\ntitle = \"Gone\"\n")?;
    assert_eq!(game.wait_own_exit()?.code(), Some(NOT_SHOWN));
    let mut game = console.play_content("title = \"Nothing\"\n")?;
    assert_eq!(game.wait_own_exit()?.code(), Some(CONTENT));
    console.computer.forget_consoles()?;
    let mut game = console.play_content("computer = \"a1\"\nnumber = 1\ntitle = \"Any\"\n")?;
    assert_eq!(game.wait_own_exit()?.code(), Some(NOT_PAIRED));
    Ok(())
}
