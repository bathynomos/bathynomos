//! The home service of the machine, as the person at its terminal sees it (docs/home-service.md).

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use anyhow::{Context, Result, bail, ensure};

const PROGRAM: &str = "/run/payload/bathynomos-home";
const UNIT: &str = "bathynomos-home.service";

/// The command that pairs the service with a console.
pub struct Pairing {
    command: Child,
    lines: Receiver<String>,
}

impl Pairing {
    pub fn start() -> Result<Self> {
        let mut command = Command::new(PROGRAM)
            .arg("pair")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("starting to pair the service")?;
        let output = command.stdout.take().context("the command has no output")?;
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                println!("the service: {line}");
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self { command, lines })
    }

    /// Whether the command has said `text` since the last text found.
    pub fn said(&self, text: &str) -> Result<bool> {
        loop {
            match self.lines.try_recv() {
                Ok(line) if line.contains(text) => return Ok(true),
                Ok(_) => {}
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => {
                    bail!("the command ended before it said `{text}`")
                }
            }
        }
    }

    /// Answers that the digits are the same.
    pub fn agree(&mut self) -> Result<()> {
        let input = self.command.stdin.as_mut();
        let input = input.context("the command has no input")?;
        input.write_all(b"yes\n").context("answering the command")
    }

    /// Waits for the end of the command, once it has said how the pairing went.
    pub fn end(mut self) -> Result<()> {
        let status = self.command.wait().context("waiting for the command")?;
        ensure!(status.success(), "the command ended with {status}");
        Ok(())
    }
}

pub fn answers() -> Result<bool> {
    let status = Command::new(PROGRAM).arg("status").status();
    Ok(status
        .context("asking for the state of the service")?
        .success())
}

/// How many consoles are connected to the service.
pub fn consoles() -> Result<usize> {
    let devices = output(Command::new(PROGRAM).arg("devices"))?;
    let connected = devices.lines().filter(|line| line.ends_with("  connected"));
    Ok(connected.count())
}

/// Whether the service has kept a save.
pub fn has_a_save() -> Result<bool> {
    let journal = output(Command::new("journalctl").args(["--unit", UNIT, "--output=cat"]))?;
    Ok(journal.contains("a save came"))
}

fn output(command: &mut Command) -> Result<String> {
    let output = command
        .output()
        .with_context(|| format!("running {command:?}"))?;
    ensure!(
        output.status.success(),
        "{command:?} ended with {}",
        output.status
    );
    String::from_utf8(output.stdout).with_context(|| format!("reading {command:?}"))
}
