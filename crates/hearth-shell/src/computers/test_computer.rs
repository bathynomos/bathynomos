//! A computer that the tests ask, through a script that stands in for `hearth-computer`.

use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use async_io::Timer;
use futures_util::future::BoxFuture;
use hearth_games::{GameId, Termination};
use hearth_library::{ComputerGame, DISC_READER, Library};
use tempfile::TempDir;

use super::{ComputerId, Computers, PairedComputer, Question, Runner};

pub(super) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The headers of a 64 by 64 PNG image, all the library reads of a cover.
pub(super) const PNG: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0\
      \0\0\0\0IDAT\0\0\0\0";

pub(super) const ADDRESS: &str = "192.0.2.7:47984";

const GAMES: &str = r#"[{"number":1,"title":"Desktop"},{"number":2,"title":"Racer"},{"number":3,"title":"Puzzle"}]"#;

struct Script {
    world: PathBuf,
}

/// Kills the script when nobody waits for it any more.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Runner for Script {
    fn run(
        &self,
        question: Question,
        answers: OwnedFd,
    ) -> BoxFuture<'_, hearth_games::Result<Termination>> {
        Box::pin(async move {
            let script = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/computers/test_computer.sh"
            );
            let child = Command::new("sh")
                .arg(script)
                .args(question.arguments)
                .env("WORLD", &self.world)
                .stdout(Stdio::from(answers))
                .spawn()?;
            let mut running = Running(child);
            let ended = loop {
                if let Some(ended) = running.0.try_wait()? {
                    break ended;
                }
                Timer::after(Duration::from_millis(2)).await;
            };
            Ok(match (ended.code(), ended.signal()) {
                (Some(status), _) => Termination::Status(status),
                (None, Some(signal)) => Termination::Signal(signal),
                (None, None) => Termination::Unknown,
            })
        })
    }
}

/// The console, and one computer of its network.
pub(super) struct World {
    dir: TempDir,
    pub library: Arc<Library>,
    pub computers: Computers,
}

impl World {
    pub fn new() -> TestResult<Self> {
        let dir = tempfile::tempdir()?;
        let data = dir.path().join("data");
        let library = Arc::new(Library::open(&data, dir.path(), Path::new(DISC_READER))?);
        let world = dir.path().join("world");
        fs::create_dir_all(world.join("covers"))?;
        let computers = Computers::new(Arc::clone(&library), Script { world });
        let world = Self {
            dir,
            library,
            computers,
        };
        world.tell("address", ADDRESS)?;
        world.tell("open", "null")?;
        world.tell("games", GAMES)?;
        Ok(world)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("world").join(name)
    }

    /// Changes the computer, as the script says.
    pub fn tell(&self, name: &str, value: impl AsRef<[u8]>) -> io::Result<()> {
        fs::write(self.file(name), value)
    }

    pub fn forget(&self, name: &str) -> io::Result<()> {
        fs::remove_file(self.file(name))
    }

    /// The first word of every question so far.
    pub fn asked(&self) -> io::Result<Vec<String>> {
        let asked = match fs::read_to_string(self.file("asked")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            asked => asked?,
        };
        let words = asked.lines().filter_map(|line| line.split(' ').next());
        Ok(words.map(str::to_owned).collect())
    }

    /// The work directories that are left.
    pub fn work_left(&self) -> io::Result<usize> {
        Ok(fs::read_dir(self.dir.path().join("data/computers/incoming"))?.count())
    }

    /// Pairs the console with the computer.
    pub fn pair(&self, can_be_woken: bool) -> TestResult<PairedComputer> {
        let work = self.library.work_directory()?;
        let mut record = format!("name = \"Desktop\"\naddress = \"{ADDRESS}\"\n");
        if can_be_woken {
            record += "hardware_address = [2, 0, 0, 0, 0, 1]\n";
        }
        fs::write(work.path().join("computer.toml"), record)?;
        fs::write(work.path().join("computer.pem"), "certificate\n")?;
        Ok(self.library.keep_computer(work, None)?)
    }

    pub fn add(&self, computer: ComputerId, number: u32, title: &str) -> TestResult<GameId> {
        let game = ComputerGame {
            number,
            title: title.to_owned(),
            cover: None,
        };
        let mut added = None;
        self.library
            .add_computer_games(&computer, &[game], |game| added = Some(game.id))?;
        added.ok_or_else(|| "not added".into())
    }

    pub fn number(&self, game: &GameId) -> TestResult<u32> {
        let entry = self.library.computer_game(game)?;
        Ok(entry.ok_or("no entry")?.number)
    }
}
