//! Downloading a file in a unit of its own, which sees nothing of the console but the
//! directory it writes in ([ADR 0041](../../../docs/adr/0041-recipes.md#sources)). A server can
//! send it anywhere over https, also to the console itself: what comes back is only worth
//! something once its SHA-256 or its signature was checked.

use std::fs;
use std::io;
use std::path::Path;

use crate::Exit;
use crate::games::{Error, Games, Result, absolute_utf8};
use crate::unit::{InstallationPlan, Termination, UnitName};

const CURL: &str = "/usr/bin/curl";

/// What curl says of a server that only gives whole files.
const NO_RANGES: i32 = 33;

/// A file to download.
#[derive(Clone, Copy, Debug)]
pub struct Fetch<'a> {
    /// An `https` address.
    pub url: &'a str,
    /// The absolute path where it goes. What an earlier download left there is gone on with,
    /// so one that is found to be wrong has to be deleted. The unit writes in the whole of
    /// its directory.
    pub file: &'a Path,
    /// Most bytes that the file may have.
    pub limit: u64,
    /// The absolute path, in the same directory, where the address that gave the file is
    /// written: another than `url` after a redirection. It is under the same limit.
    pub origin: Option<&'a Path>,
}

impl Fetch<'_> {
    /// The command line, program first, when `present` bytes are there already.
    fn command(&self, file: &str, origin: Option<&str>, present: u64) -> Vec<String> {
        let mut command: Vec<_> = [
            CURL,
            // No settings but these.
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--location",
            "--proto",
            "=https",
            // The server learns nothing of the console but its address.
            "--user-agent",
            "curl",
            "--connect-timeout",
            "30",
            // Less than a byte a second for a minute: the connection is lost.
            "--speed-limit",
            "1",
            "--speed-time",
            "60",
        ]
        .map(str::to_owned)
        .into();
        if present > 0 {
            command.extend(["--continue-at".to_owned(), present.to_string()]);
        }
        if let Some(origin) = origin {
            let written = format!("%output{{{origin}}}%{{url_effective}}");
            command.extend(["--write-out".to_owned(), written]);
        }
        command.extend(["--output", file, "--url", self.url].map(str::to_owned));
        command
    }

    /// Bytes of the file that are there.
    fn present(&self) -> io::Result<u64> {
        match fs::metadata(self.file) {
            Ok(metadata) => Ok(metadata.len()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(error) => Err(error),
        }
    }
}

impl Games {
    /// Downloads a file, or the rest of it; how much there is of it tells how far it is.
    /// `cancelled` is that of [`install`](Self::install). Whether it is the right file is for
    /// the caller to check.
    pub async fn fetch(&self, fetch: Fetch<'_>, cancelled: impl Future<Output = ()>) -> Result<()> {
        let file = absolute_utf8(fetch.file)?;
        let directory = fetch
            .file
            .parent()
            .ok_or_else(|| Error::InvalidPath(fetch.file.to_owned()))?;
        let directory = absolute_utf8(directory)?;
        let origin = fetch.origin.map(absolute_utf8).transpose()?;
        let mut cancelled = std::pin::pin!(cancelled);
        loop {
            let mut present = fetch.present()?;
            // The rest of a whole file is an error for a server.
            if present > 0 && present == fetch.limit {
                return Ok(());
            }
            if present > fetch.limit {
                fs::remove_file(fetch.file)?;
                present = 0;
            }
            let exit = self
                .run_installation(
                    InstallationPlan {
                        unit: &UnitName::generate_installation(),
                        program: CURL,
                        command: fetch.command(file, origin, present),
                        engine: None,
                        files: &[],
                        content_dir: None,
                        staging_dir: directory,
                        address_families: &["AF_INET", "AF_INET6", "AF_NETLINK"],
                        download: Some(fetch.limit),
                        store: None,
                        is_shown: false,
                        paths: self.paths(),
                    },
                    |_| {},
                    cancelled.as_mut(),
                )
                .await?;
            let now = fetch.present()?;
            return match exit {
                Exit::Crashed(Termination::Status(NO_RANGES)) if present > 0 => {
                    fs::remove_file(fetch.file)?;
                    continue;
                }
                // Some answers that are no error bring nothing either.
                Exit::Normal if now > 0 => Ok(()),
                Exit::Normal => Err(Error::NotGiven),
                // The kernel let it write no more.
                _ if now > 0 && now == fetch.limit => {
                    fs::remove_file(fetch.file)?;
                    Err(Error::NotGiven)
                }
                exit => Err(failure(exit)),
            };
        }
    }
}

/// Why a download failed, by the status of curl. [`Exit`] names some for an engine; those of
/// curl mean that the server was not found (6) or did not answer (7).
fn failure(exit: Exit) -> Error {
    match exit {
        Exit::DisplayLost | Exit::SaveFailed => Error::Unreachable,
        Exit::Crashed(Termination::Status(status)) => match status {
            // An address that is not https or not one, an answer that is not http, an error,
            // too many redirections.
            1 | 3 | 8 | 22 | 47 => Error::NotGiven,
            // The connection was cut, timed out, or could not be made secure. A clock that is
            // wrong refuses every certificate (60) until the network sets it.
            16 | 18 | 28 | 35 | 52 | 55 | 56 | 60 | 92 | 95 => Error::Unreachable,
            _ => Error::InstallationFailed(exit),
        },
        exit => Error::InstallationFailed(exit),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader};
    use std::process::{Child, Command, Stdio};

    use tempfile::TempDir;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A server on this machine that has the file `quest`, and what is downloaded from it.
    struct Bench {
        dir: TempDir,
        server: Child,
        address: String,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            // It may have ended.
            let _ = self.server.kill();
            let _ = self.server.wait();
        }
    }

    impl Bench {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let dir = tempfile::tempdir()?;
            let made = Command::new("openssl")
                .args([
                    "req",
                    "-x509",
                    "-noenc",
                    "-days",
                    "2",
                    "-subj",
                    "/CN=localhost",
                ])
                .args(["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256"])
                .args(["-addext", "subjectAltName=DNS:localhost"])
                .args(["-keyout", "key.pem", "-out", "certificate.pem"])
                .current_dir(dir.path())
                .stderr(Stdio::null())
                .status()?;
            assert!(made.success());
            let mut server = Command::new("python3")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/server.py"))
                .current_dir(dir.path())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let mut port = String::new();
            let output = server.stdout.take().ok_or("no output")?;
            BufReader::new(output).read_line(&mut port)?;
            Ok(Self {
                dir,
                server,
                address: format!("https://localhost:{}", port.trim()),
            })
        }

        /// Downloads `path` over the first bytes `present` of the file, as the unit does.
        /// Gives the status of curl and what is then there.
        fn fetch(
            &self,
            path: &str,
            limit: u64,
            present: &str,
        ) -> Result<(Option<i32>, String), Box<dyn std::error::Error>> {
            let file = self.dir.path().join("file");
            fs::write(&file, present)?;
            let url = format!("{}{path}", self.address);
            let fetch = Fetch {
                url: &url,
                file: &file,
                limit,
                origin: None,
            };
            let status = self.run(&fetch, present.len() as u64)?;
            Ok((status, fs::read_to_string(file)?))
        }

        fn run(
            &self,
            fetch: &Fetch<'_>,
            present: u64,
        ) -> Result<Option<i32>, Box<dyn std::error::Error>> {
            let origin = fetch.origin.map(absolute_utf8).transpose()?;
            let command = fetch.command(absolute_utf8(fetch.file)?, origin, present);
            let status = Command::new("prlimit")
                .arg(format!("--fsize={}", fetch.limit))
                .args(command)
                .env("CURL_CA_BUNDLE", self.dir.path().join("certificate.pem"))
                .env("NO_PROXY", "localhost")
                .stderr(Stdio::null())
                .status()?;
            Ok(status.code())
        }
    }

    #[test]
    fn a_file_is_downloaded_whole_or_from_where_it_stopped() -> TestResult {
        let bench = Bench::new()?;
        let whole = |found: (Option<i32>, String)| found == (Some(0), "the quest".to_owned());
        assert!(whole(bench.fetch("/quest", 9, "")?));
        assert!(whole(bench.fetch("/moved", 9, "")?));
        assert!(whole(bench.fetch("/quest", 9, "the ")?));
        assert_eq!(bench.fetch("/whole", 9, "the ")?.0, Some(NO_RANGES));
        Ok(())
    }

    #[test]
    fn the_address_that_gave_a_file_is_told() -> TestResult {
        let bench = Bench::new()?;
        let [file, origin] = ["file", "origin"].map(|name| bench.dir.path().join(name));
        for path in ["/quest", "/moved"] {
            let url = format!("{}{path}", bench.address);
            let fetch = Fetch {
                url: &url,
                file: &file,
                limit: 1024,
                origin: Some(&origin),
            };
            assert_eq!(bench.run(&fetch, 0)?, Some(0));
            let given = format!("{}/quest", bench.address);
            assert_eq!(fs::read_to_string(&origin)?, given, "{path}");
        }
        Ok(())
    }

    #[test]
    fn a_download_stays_within_its_limit_and_on_https() -> TestResult {
        let bench = Bench::new()?;
        for (path, present) in [("/quest", ""), ("/quest", "the "), ("/endless", "")] {
            let (status, found) = bench.fetch(path, 8, present)?;
            assert_ne!(status, Some(0), "{path}");
            assert_eq!(found.len(), 8, "{path}");
        }
        for (path, status) in [("/missing", 22), ("/plain", 1)] {
            assert_eq!(bench.fetch(path, 9, "")?, (Some(status), String::new()));
        }
        Ok(())
    }

    #[test]
    fn a_network_that_does_not_answer_is_told_from_a_file_that_is_not_there() {
        let of_curl = |status| failure(Exit::of_main_process(1, status));
        for status in [6, 7, 28, 35, 56, 60] {
            assert!(matches!(of_curl(status), Error::Unreachable), "{status}");
        }
        for status in [1, 22, 47] {
            assert!(matches!(of_curl(status), Error::NotGiven), "{status}");
        }
        // No room, and what systemd says of a unit it could not set up.
        for status in [2, 23, 27, 203, 226] {
            let failed = of_curl(status);
            assert!(matches!(failed, Error::InstallationFailed(_)), "{status}");
        }
    }
}
