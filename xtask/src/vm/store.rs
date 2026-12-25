//! The store of the tests as the guest finds it: its server runs in the harness, and has the
//! Windows test game.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use hearth_test_store::Server;
use serde_json::json;

use super::save::{RECORDING_SECONDS, TICKS_PER_SECOND};
use crate::repo_root;

/// The address of the server in the network of the guest, which QEMU answers for, and which the
/// recipe of the store gives its program.
pub const ADDRESS: &str = "10.0.2.101:80";

const GAME: &str = "quest";
const PROGRAM: &str = "hearth-test.exe";
/// The file of its save that grows with the time played.
const PLAYED: &str = "played";

pub struct Store {
    server: Server,
    /// What QEMU runs for each connection to the server.
    pub command: String,
}

impl Store {
    /// Opens the store with one game, whose program is `program`.
    pub fn open(program: &Path) -> Result<Self> {
        let content =
            fs::read(program).with_context(|| format!("failed to read {}", program.display()))?;
        let server = Server::start().context("failed to start the server of the store")?;
        let answer = json!({
            "program": PROGRAM,
            "saves": { "saves": { "in": "user", "path": "AppData/Roaming/Hearth Test" } },
        });
        server.publish(GAME, "Hearth Test", &[(PROGRAM, &content)], answer);
        let address = server.address();
        let port = address.rsplit(':').next().unwrap_or_default();
        let relay = repo_root().join("tests/online/relay.py");
        let command = format!("python3 '{}' {port}", relay.display());
        Ok(Self { server, command })
    }

    /// Checks that the player is signed in, and that the save of a game played once with the
    /// recording came to the store.
    pub fn check(&self) -> Result<()> {
        ensure!(self.server.has_session(), "nobody signed in to the store");
        let save = self.server.save(GAME).context("the store got no save")?;
        let played = save
            .get(PLAYED)
            .with_context(|| format!("the save at the store holds {:?}", save.keys()))?;
        let seconds = u32::try_from(played.len())? / TICKS_PER_SECOND;
        ensure!(
            seconds >= RECORDING_SECONDS * 9 / 10,
            "the save at the store tells of {seconds}s of {RECORDING_SECONDS}s of play"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::Shutdown;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::Command;

    use super::*;

    #[test]
    fn the_relay_leads_to_the_server() -> Result<()> {
        let program = tempfile::NamedTempFile::new()?;
        let store = Store::open(program.path())?;
        let (mut guest, connection) = UnixStream::pair()?;
        let mut relay = Command::new("sh")
            .args(["-c", &store.command])
            .stdin(OwnedFd::from(connection))
            .spawn()?;
        let code = hearth_test_store::CODE;
        write!(
            guest,
            "POST /session HTTP/1.1\r\nContent-Length: {}\r\n\r\n{code}",
            code.len()
        )?;
        let mut answer = String::new();
        guest.read_to_string(&mut answer)?;
        guest.shutdown(Shutdown::Both)?;
        ensure!(relay.wait()?.success(), "the relay failed");
        ensure!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
        assert!(store.server.has_session());
        assert!(store.check().is_err(), "no save came");
        Ok(())
    }
}
