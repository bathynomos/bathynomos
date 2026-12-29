//! The real init, with a shell script in place of the engine and a stand-in for
//! `bathynomos-app-network`.
//!
//! They need user namespaces without privileges, and a user other than root:
//! root keeps its privileges in the programs it starts.

use std::fs;
use std::io::{ErrorKind, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;

use bathynomos_test_unit::{Unit, wait_for};
use rustix::net::sockopt::socket_peercred;
use tempfile::TempDir;

type TestResult = anyhow::Result<()>;

/// Plays until it is told to end, then ends with a status of its own.
const UNTIL_TOLD: &str = "trap 'exit 5' TERM; : > started; while :; do sleep 0.02; done";

/// The directory of a unit, which is that of the script too, and the service in it.
struct Console {
    dir: TempDir,
    service: UnixListener,
}

impl Console {
    fn new() -> anyhow::Result<Console> {
        let dir = tempfile::tempdir()?;
        let service = UnixListener::bind(dir.path().join("bathynomos-app-network"))?;
        Ok(Console { dir, service })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Starts the init on `script`, as the first process of its unit.
    fn start(&self, script: &str) -> anyhow::Result<Unit> {
        let mut init = Command::new("unshare");
        init.args(["--user", "--map-current-user", "--pid", "--mount-proc"])
            .args(["--fork", "--kill-child"])
            .arg(env!("CARGO_BIN_EXE_bathynomos-engine-init"))
            .args(["--", "sh", "-c", script])
            .current_dir(self.dir.path())
            .env("XDG_RUNTIME_DIR", self.dir.path());
        Unit::start(init, &self.path("unit"))
    }

    /// Joins the network of the unit that asks.
    fn join(&self) -> anyhow::Result<UnixStream> {
        let (mut connection, _) = self.service.accept()?;
        connection.write_all(b"1")?;
        Ok(connection)
    }
}

#[test]
fn the_network_is_joined_for_as_long_as_the_engine_runs() -> TestResult {
    let console = Console::new()?;
    let mut unit = console.start(UNTIL_TOLD)?;
    let (mut connection, _) = console.service.accept()?;
    let asking = socket_peercred(&connection)?.pid;
    assert_eq!(asking.to_string(), unit.first()?);
    assert!(!console.path("started").exists(), "it did not wait");
    connection.write_all(b"1")?;
    wait_for(&console.path("started"))?;
    connection.set_nonblocking(true)?;
    let open = connection.read(&mut [0]).map_err(|error| error.kind());
    assert_eq!(open, Err(ErrorKind::WouldBlock));

    unit.signal_first("TERM")?;
    assert_eq!(unit.status()?, 5);
    assert_eq!(connection.read(&mut [0])?, 0);
    Ok(())
}

#[test]
fn the_engine_reaches_neither_the_service_nor_the_connection() -> TestResult {
    let console = Console::new()?;
    let script = r#"
        ls -l /proc/self/fd | grep -v ' [0-2] -> ' | grep -c socket > sockets
        : > found
        [ -S bathynomos-app-network ] && echo directly >> found
        umount "$PWD/bathynomos-app-network" 2> /dev/null && echo uncovered >> found
        unshare --user --map-root-user --mount sh -c '
            umount "$PWD/bathynomos-app-network" 2> /dev/null
            [ -S bathynomos-app-network ] && echo "in a namespace" >> found'
        ls /proc/1/root/ > /dev/null 2>&1 && echo "through the init" >> found
        readlink /proc/1/fd/0 && echo "what the init has open" >> found
        exit 0
    "#;
    let mut unit = console.start(script)?;
    let _connection = console.join()?;
    assert_eq!(unit.status()?, 0);
    assert_eq!(fs::read_to_string(console.path("sockets"))?, "0\n");
    assert_eq!(fs::read_to_string(console.path("found"))?, "");
    Ok(())
}

#[test]
fn an_engine_whose_network_fails_starts_without_one() -> TestResult {
    let console = Console::new()?;
    let mut unit = console.start("[ ! -S bathynomos-app-network ]")?;
    drop(console.service.accept()?);
    assert_eq!(unit.status()?, 0);
    Ok(())
}

#[test]
fn an_engine_told_to_end_while_it_waits_for_its_network_ends() -> TestResult {
    let console = Console::new()?;
    let mut unit = console.start("while :; do sleep 0.02; done")?;
    let (mut connection, _) = console.service.accept()?;
    unit.signal_first("TERM")?;
    connection.write_all(b"1")?;
    assert_eq!(unit.status()?, 128 + 15);
    Ok(())
}

#[test]
fn the_status_tells_how_the_engine_ended() -> TestResult {
    for (script, status) in [
        ("exit 0", 0),
        ("exit 7", 7),
        ("kill -s SEGV $$", 128 + 11),
        // What it leaves behind ends with it.
        ("(sleep 60 &); exit 3", 3),
    ] {
        let console = Console::new()?;
        let mut unit = console.start(script)?;
        let _connection = console.join()?;
        assert_eq!(unit.status()?, status, "{script}");
    }
    Ok(())
}
