//! The program from outside: how it starts, answers a terminal, and ends.

use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, ChildStderr, Command, Output, Stdio};

use bathynomos_game_files::format::GameTypes;
use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::scan::{FoundGame, MAX_DEPTH, Search};
use bathynomos_id::SystemId;
use rustix::process::{Pid, Signal, kill_process};

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn program(data: &Path, command: &str) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_bathynomos-home"));
    program
        .env_clear()
        .env("BATHYNOMOS_HOME_DATA", data)
        .arg(command);
    program
}

/// A service that runs, ended with the test.
struct Running {
    process: Child,
    log: BufReader<ChildStderr>,
}

impl Running {
    /// Starts a service and waits until it takes commands.
    fn start(command: &mut Command) -> Outcome<Self> {
        let mut process = command.stderr(Stdio::piped()).spawn()?;
        let log = process.stderr.take().ok_or("no log")?;
        let mut running = Self {
            process,
            log: BufReader::new(log),
        };
        let mut line = String::new();
        while !line.contains("keeps its data in") {
            line.clear();
            if running.log.read_line(&mut line)? == 0 {
                return Err("the service ended".into());
            }
        }
        Ok(running)
    }

    /// Sends a signal, and gives how the service ended and the rest of its log.
    fn end(&mut self, signal: Signal) -> Outcome<(std::process::ExitStatus, String)> {
        kill_process(Pid::from_child(&self.process), signal)?;
        let mut log = String::new();
        self.log.read_to_string(&mut log)?;
        Ok((self.process.wait()?, log))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // It has already ended in most tests.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn status(data: &Path) -> std::io::Result<Output> {
    program(data, "status").output()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_service_answers_the_terminal_until_it_is_told_to_stop() -> Outcome {
    let root = tempfile::tempdir()?;
    let data = root.path().join("data");
    let games = root.path().join("games");
    std::fs::create_dir(&games)?;
    let mut service = Running::start(
        program(&data, "serve")
            .args(["--name", "Attic", "--allow", "100.64.0.0/10"])
            .env("BATHYNOMOS_HOME_GAMES", &games),
    )?;

    let answer = status(&data)?;
    assert!(answer.status.success(), "{}", text(&answer.stderr));
    let shown = text(&answer.stdout);
    for expected in [
        "Attic",
        env!("CARGO_PKG_VERSION"),
        &data.display().to_string(),
        &games.display().to_string(),
        "100.64.0.0/10",
    ] {
        assert!(shown.contains(expected), "no {expected} in:\n{shown}");
    }

    let (ended, log) = service.end(Signal::TERM)?;
    assert_eq!(ended.code(), Some(0), "{log}");
    assert!(log.contains("stops"), "{log}");
    assert!(!data.join("control.sock").exists());

    let answer = status(&data)?;
    assert_eq!(answer.status.code(), Some(1));
    let error = text(&answer.stderr);
    assert!(error.contains("no home service runs on"), "{error}");
    Ok(())
}

#[test]
fn a_second_service_is_refused_and_a_killed_one_is_replaced() -> Outcome {
    let root = tempfile::tempdir()?;
    let mut first = Running::start(&mut program(root.path(), "serve"))?;

    let second = program(root.path(), "serve").output()?;
    assert_eq!(second.status.code(), Some(1));
    let error = text(&second.stderr);
    assert!(error.contains("another home service runs on"), "{error}");
    assert!(status(root.path())?.status.success());

    let (ended, _) = first.end(Signal::KILL)?;
    assert_eq!(ended.signal(), Some(Signal::KILL.as_raw()));
    assert!(root.path().join("control.sock").exists());

    let _second = Running::start(&mut program(root.path(), "serve"))?;
    assert!(status(root.path())?.status.success());
    Ok(())
}

#[test]
fn an_empty_variable_is_not_a_setting() -> Outcome {
    let root = tempfile::tempdir()?;
    let mut serve = program(root.path(), "serve");
    for name in ["GAMES", "NAME", "ALLOW", "HISTORY_LIMIT"] {
        serve.env(format!("BATHYNOMOS_HOME_{name}"), "");
    }
    let _service = Running::start(&mut serve)?;
    let answer = status(root.path())?;
    let shown = text(&answer.stdout);
    assert!(answer.status.success(), "{}", text(&answer.stderr));
    assert!(!shown.contains("Games:"), "{shown}");
    Ok(())
}

#[test]
fn a_wrong_setting_is_explained() -> Outcome {
    let root = tempfile::tempdir()?;
    for (variable, value, expected) in [
        (
            "BATHYNOMOS_HOME_ALLOW",
            "10.8.0.0/24,10.9.0.7/24",
            "10.9.0.0/24",
        ),
        ("BATHYNOMOS_HOME_HISTORY_LIMIT", "lots", "such as 20G"),
        ("BATHYNOMOS_HOME_NAME", " ", "a name has"),
        ("BATHYNOMOS_HOME_GAMES", "/missing", "cannot open /missing"),
    ] {
        let refused = program(root.path(), "serve")
            .env(variable, value)
            .output()?;
        assert!(!refused.status.success(), "{variable}={value}");
        let error = text(&refused.stderr);
        assert!(error.contains(expected), "{variable}={value}: {error}");
    }
    Ok(())
}

#[test]
fn the_program_reads_the_discs_of_the_directory_itself() -> Outcome {
    let root = tempfile::tempdir()?;
    let games = root.path().join("games");
    std::fs::create_dir(&games)?;
    let disc = include_bytes!("../../bathynomos-library/tests/discs/cdzl.chd");
    std::fs::write(games.join("Disc.chd"), disc)?;
    let search = Search {
        folders: &[games],
        depth: MAX_DEPTH,
        may_be_games: false,
        types: &GameTypes::known(&SystemId::ALL),
        installers: true,
        listed: &[],
        disc_reader: Path::new(env!("CARGO_BIN_EXE_bathynomos-home")),
    };
    let found = search
        .run(&Interrupt::new(), |_| {})?
        .ok_or("interrupted")?;
    let games = found.examined.iter().flat_map(|examined| &examined.games);
    let systems: Vec<_> = games.map(FoundGame::system).collect();
    assert_eq!(systems, [SystemId::Ps1]);
    Ok(())
}
