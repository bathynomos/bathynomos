//! Runs the program of the store for the tests, without the unit it runs in.

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hearth_games::Pace;
use hearth_library::{StoreNotRun, StoreQuestion, StoreRunner};
use hearth_test_store::{ADDRESS, Server};
use rustix::process::{Pid, Signal, kill_process};

/// Where a unit shows the directory of the request.
const REQUEST: &str = "/run/hearth/request";

/// Runs programs as the service manager does, but for their sandbox.
pub struct Runner {
    address: String,
    /// In place of the store: a shell script that gets the directory of the request.
    script: Option<String>,
    asked: Mutex<Vec<String>>,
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
        let text = String::from_utf8_lossy(question.text).replace(REQUEST, &directory);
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
        loop {
            match pace() {
                Pace::Run => kill_process(id, Signal::CONT)?,
                Pace::Freeze => kill_process(id, Signal::STOP)?,
                Pace::Stop => {
                    program.kill()?;
                    program.wait()?;
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
            match lines.recv_timeout(Duration::from_millis(5)) {
                Ok(line) => answered(&line),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        program.wait()?;
        Ok(())
    }
}
