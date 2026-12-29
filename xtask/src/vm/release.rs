//! A release of BathynomOS or of its apps, or a catalogue, published in the network of the guest
//! in place of the one on GitHub: `tests/online/release.py` serves it, with a certificate of
//! its own.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::{repo_root, run_command};

/// The server from which the image downloads its updates.
pub const HOST: &str = "github.com";
/// Its address in the network of the guest, which QEMU answers for.
pub const ADDRESS: &str = "10.0.2.100";

pub struct Release {
    /// The certificate that the guest has to trust, in PEM.
    pub certificate: String,
    /// What QEMU runs for each connection to the server.
    pub command: String,
}

impl Release {
    /// Publishes `files`, a directory; `identity` is where the certificate and the key of
    /// the server go. The one named `in_parts` comes a part at a time.
    pub fn publish(files: &Path, identity: &Path, in_parts: Option<&str>) -> Result<Self> {
        run_command(
            Command::new("openssl")
                .args(["req", "-x509", "-noenc", "-days", "2"])
                .args(["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256"])
                .args(["-subj", &format!("/CN={HOST}")])
                .args(["-addext", &format!("subjectAltName=DNS:{HOST}")])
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
        let server = repo_root().join("tests/online/release.py");
        let files = std::path::absolute(files).context("invalid path of the release")?;
        let mut command = format!(
            "python3 '{}' '{}' '{}'",
            server.display(),
            files.display(),
            identity.display()
        );
        if let Some(name) = in_parts {
            command.push_str(&format!(" --in-parts '{name}'"));
        }
        Ok(Self {
            certificate,
            command,
        })
    }
}
