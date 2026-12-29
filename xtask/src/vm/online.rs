//! A server of the internet, answered for in the network of the guest by a program of
//! `tests/online`, with a certificate of its own.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::{repo_root, run_command};

/// Its address in the network of the guest, which QEMU answers for.
pub const ADDRESS: &str = "10.0.2.100";

pub struct Server {
    /// The names by which the guest looks for it.
    pub hosts: &'static [&'static str],
    /// The certificate that the guest has to trust, in PEM.
    pub certificate: String,
    /// What QEMU runs for each connection to the server.
    pub command: String,
}

impl Server {
    /// Publishes `files`, a directory, as a release of BathynomOS or of its apps, or a catalogue,
    /// in place of those on GitHub. The one named `in_parts` comes a part at a time. `identity`
    /// is where the certificate and the key of the server go.
    pub fn of_a_release(files: &Path, identity: &Path, in_parts: Option<&str>) -> Result<Self> {
        let files = std::path::absolute(files).context("invalid path of the release")?;
        let mut arguments = format!("'{}' '{}'", files.display(), identity.display());
        if let Some(name) = in_parts {
            arguments.push_str(&format!(" --in-parts '{name}'"));
        }
        Self::new(&["github.com"], identity, "release.py", &arguments)
    }

    /// Answers as RetroAchievements does, for the one game `game`. `identity` is as in
    /// [`Self::of_a_release`].
    pub fn of_achievements(game: &Path, identity: &Path) -> Result<Self> {
        let game = std::path::absolute(game).context("invalid path of the game")?;
        Self::new(
            &["retroachievements.org", "media.retroachievements.org"],
            identity,
            "achievements.py",
            &format!("'{}' '{}'", game.display(), identity.display()),
        )
    }

    fn new(
        hosts: &'static [&'static str],
        identity: &Path,
        program: &str,
        arguments: &str,
    ) -> Result<Self> {
        let names = hosts.join(",DNS:");
        run_command(
            Command::new("openssl")
                .args(["req", "-x509", "-noenc", "-days", "2"])
                .args(["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256"])
                .args(["-subj", &format!("/CN={}", hosts[0])])
                .args(["-addext", &format!("subjectAltName=DNS:{names}")])
                .arg("-keyout")
                .arg(identity)
                .arg("-out")
                .arg(identity.with_extension("crt")),
        )?;
        let certificate = fs::read_to_string(identity.with_extension("crt"))
            .context("failed to read the certificate of the server")?;
        let key = fs::read_to_string(identity).context("failed to read the key of the server")?;
        fs::write(identity, format!("{certificate}{key}"))
            .with_context(|| format!("failed to write {}", identity.display()))?;
        let program = repo_root().join("tests/online").join(program);
        Ok(Self {
            hosts,
            certificate,
            command: format!("python3 '{}' {arguments}", program.display()),
        })
    }
}
