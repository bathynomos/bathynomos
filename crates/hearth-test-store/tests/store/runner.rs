//! Runs the program of the store for the tests, without the unit it runs in.

use std::fs;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::os::unix::fs::FileTypeExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hearth_games::Pace;
use hearth_library::{StoreNotRun, StoreQuestion, StoreRunner};
use hearth_test_store::{ADDRESS, Server};
use rustix::fs::{CWD, FileType, Mode, mknodat};
use rustix::process::{Pid, Signal, kill_process};

/// Where a unit shows the directory of the request, and the game in it.
const REQUEST: &str = "/run/hearth/request";
const GAME: &str = "/run/hearth/request/game";

/// Runs programs as the service manager does, but for their sandbox.
pub struct Runner {
    address: String,
    /// In place of the store: a shell script that gets the directory of the request.
    script: Option<String>,
    asked: Mutex<Vec<String>>,
}

/// Does with copies what an overlay does in a unit, which not every machine of the tests may
/// mount: a directory shows the files `lower` with the changes `upper`, and gets the program's.
struct Overlay {
    lower: PathBuf,
    upper: PathBuf,
    shown: PathBuf,
}

impl Overlay {
    fn mount(lower: &Path, upper: &Path) -> io::Result<Self> {
        let shown = upper.with_extension("shown");
        if shown.exists() {
            fs::remove_dir_all(&shown)?;
        }
        copy(lower, &shown)?;
        for change in files(upper)? {
            let (from, to) = (upper.join(&change), shown.join(&change));
            if !fs::symlink_metadata(&from)?.file_type().is_char_device() {
                write(&from, &to)?;
            } else if to.exists() {
                fs::remove_file(to)?;
            }
        }
        Ok(Self {
            lower: lower.to_owned(),
            upper: upper.to_owned(),
            shown,
        })
    }

    fn unmount(&self) -> io::Result<()> {
        fs::remove_dir_all(&self.upper)?;
        fs::create_dir(&self.upper)?;
        for file in files(&self.shown)? {
            let shown = self.shown.join(&file);
            let is_as_before = fs::read(self.lower.join(&file)).ok() == Some(fs::read(&shown)?);
            if !is_as_before {
                write(&shown, &self.upper.join(&file))?;
            }
        }
        for file in files(&self.lower)? {
            if !self.shown.join(&file).exists() {
                let hidden = self.upper.join(&file);
                fs::create_dir_all(hidden.parent().unwrap_or(&self.upper))?;
                mknodat(CWD, hidden, FileType::CharacterDevice, Mode::empty(), 0)?;
            }
        }
        fs::remove_dir_all(&self.shown)
    }
}

/// The paths of the files below `root`, from there.
fn files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            } else if let Ok(path) = entry.path().strip_prefix(root) {
                files.push(path.to_owned());
            }
        }
    }
    Ok(files)
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    files(from)?
        .iter()
        .try_for_each(|file| write(&from.join(file), &to.join(file)))
}

fn write(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(directory) = to.parent() {
        fs::create_dir_all(directory)?;
    }
    fs::copy(from, to).map(|_| ())
}

impl StoreRunner for Runner {
    fn ask(
        &self,
        question: StoreQuestion<'_>,
        answered: &mut dyn FnMut(&[u8]),
        pace: &dyn Fn() -> Pace,
    ) -> Result<(), StoreNotRun> {
        self.run(question, answered, pace).map_err(|error| {
            println!("{error}");
            StoreNotRun
        })
    }
}

impl Runner {
    /// One that runs `script` in place of the store, if there is one.
    pub fn new(server: &Server, script: Option<String>) -> Self {
        Self {
            address: server.address(),
            script,
            asked: Mutex::default(),
        }
    }

    /// The requests since the last call.
    pub fn asked(&self) -> Vec<String> {
        let asked = self.asked.lock();
        asked
            .map(|mut asked| std::mem::take(&mut *asked))
            .unwrap_or_default()
    }

    fn run(
        &self,
        question: StoreQuestion<'_>,
        answered: &mut dyn FnMut(&[u8]),
        pace: &dyn Fn() -> Pace,
    ) -> io::Result<()> {
        let directory = question.request_dir.display().to_string();
        let changes = question.request_dir.join("game");
        let overlay = match question.updated {
            Some(updated) => Some(Overlay::mount(updated, &changes)?),
            None => None,
        };
        let game = overlay.as_ref().map_or(&changes, |overlay| &overlay.shown);
        let text = String::from_utf8_lossy(question.text)
            .replace(GAME, &game.display().to_string())
            .replace(REQUEST, &directory);
        let request: serde_json::Value = serde_json::from_str(&text)?;
        if let (Ok(mut asked), Some(name)) = (self.asked.lock(), request["request"].as_str()) {
            asked.push(name.to_owned());
        }
        let mut command = match &self.script {
            Some(script) => {
                let mut command = Command::new("sh");
                command.args(["-c", script, "sh", &directory]);
                command
            }
            None => Command::new(env!("CARGO_BIN_EXE_hearth-test-store")),
        };
        let mut program = command
            .env(ADDRESS, &self.address)
            .env("HEARTH_STORE_STATE", question.state_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        if let Some(mut input) = program.stdin.take() {
            // A script reads nothing.
            let _ = input.write_all(text.as_bytes());
        }
        let (sender, lines) = mpsc::channel();
        if let Some(output) = program.stdout.take() {
            thread::spawn(move || {
                for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        let id = Pid::from_child(&program);
        let mut is_stopped = false;
        loop {
            match pace() {
                Pace::Run => kill_process(id, Signal::CONT)?,
                Pace::Freeze => kill_process(id, Signal::STOP)?,
                Pace::Stop => {
                    program.kill()?;
                    is_stopped = true;
                    break;
                }
            }
            match lines.recv_timeout(Duration::from_millis(5)) {
                Ok(line) => answered(&line),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        program.wait()?;
        if let Some(overlay) = overlay {
            overlay.unmount()?;
        }
        if is_stopped {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
}
