//! Carries a request, with `curl`.

use std::io::{self, Read as _, Write as _};
use std::process::{Command, Stdio};

use bathynomos_rcheevos::service::Request;

const CURL: &str = "/usr/bin/curl";

/// The longest that a request may take, in seconds.
const LONGEST: &str = "120";

pub(crate) struct Curl {
    user_agent: String,
    protocols: &'static str,
}

/// What a server answered.
pub(crate) struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Curl {
    pub(crate) fn new(user_agent: String) -> Self {
        Self {
            user_agent,
            protocols: "=https",
        }
    }

    /// For a server of a test, which has no certificate.
    #[cfg(test)]
    pub(crate) fn without_encryption(user_agent: &str) -> Self {
        Self {
            user_agent: user_agent.to_owned(),
            protocols: "=http",
        }
    }

    /// None when no answer came in full, or one longer than `limit` bytes. The body of the
    /// request, which has secrets, goes through a pipe and not in the command line, which every
    /// process of the unit could read.
    pub(crate) fn send(&self, request: &Request, limit: u64) -> io::Result<Option<Reply>> {
        let mut command = Command::new(CURL);
        command
            // No file of settings.
            .args(["--disable", "--silent", "--globoff", "--compressed"])
            .args(["--proto", self.protocols])
            .args(["--user-agent", &self.user_agent])
            .args(["--connect-timeout", "30", "--max-time", LONGEST])
            .args(["--write-out", "%{stderr}%{response_code}"])
            .args(["--url", &request.url])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if request.body.is_some() {
            command.args(["--data-binary", "@-"]);
        }
        let mut curl = command.spawn()?;
        if let (Some(mut input), Some(body)) = (curl.stdin.take(), &request.body) {
            // An error means that curl ended, which its status tells.
            let _ = input.write_all(body.as_bytes());
        }
        let mut body = Vec::new();
        if let Some(output) = curl.stdout.take() {
            output.take(limit + 1).read_to_end(&mut body)?;
        }
        if body.len() as u64 > limit {
            curl.kill()?;
            curl.wait()?;
            return Ok(None);
        }
        let end = curl.wait_with_output()?;
        let status = String::from_utf8_lossy(&end.stderr).trim().parse().ok();
        Ok(status
            .filter(|_| end.status.success())
            .map(|status| Reply { status, body }))
    }
}
