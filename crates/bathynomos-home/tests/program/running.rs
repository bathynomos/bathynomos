//! The program, started as a test needs it.

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};

pub type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub fn program(data: &Path, command: &str) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_bathynomos-home"));
    program
        .env_clear()
        .env("BATHYNOMOS_HOME_DATA", data)
        .arg(command);
    program
}

/// A service that runs, ended with the test.
pub struct Running {
    process: Child,
    log: Arc<Mutex<String>>,
    reader: Option<JoinHandle<()>>,
}

impl Running {
    /// Starts a service and waits until it takes commands.
    pub fn start(command: &mut Command) -> Outcome<Self> {
        let mut process = command.stderr(Stdio::piped()).spawn()?;
        let lines = BufReader::new(process.stderr.take().ok_or("no log")?).lines();
        let log = Arc::new(Mutex::new(String::new()));
        let kept = Arc::clone(&log);
        let reader = thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                *lock(&kept) += &(line + "\n");
            }
        });
        let running = Self {
            process,
            log,
            reader: Some(reader),
        };
        while !running.log().contains("keeps its data in") {
            if running.reader.as_ref().is_none_or(JoinHandle::is_finished) {
                return Err(format!("the service ended: {}", running.log()).into());
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(running)
    }

    /// What it logged so far.
    pub fn log(&self) -> String {
        lock(&self.log).clone()
    }

    /// Sends a signal, and gives how the service ended and its log.
    pub fn end(&mut self, signal: Signal) -> Outcome<(ExitStatus, String)> {
        kill_process(Pid::from_child(&self.process), signal)?;
        let status = self.process.wait()?;
        if let Some(reader) = self.reader.take() {
            reader.join().map_err(|_| "the log was not read")?;
        }
        Ok((status, self.log()))
    }
}

fn lock(log: &Mutex<String>) -> MutexGuard<'_, String> {
    log.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Running {
    fn drop(&mut self) {
        // It has already ended in most tests.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub fn status(data: &Path) -> std::io::Result<Output> {
    program(data, "status").output()
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
