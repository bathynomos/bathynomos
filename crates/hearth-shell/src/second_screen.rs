//! A phone, a tablet or a computer whose browser shows the second screen of
//! games (`docs/adr/0047-a-phone-as-second-screen.md`): what the console keeps
//! of each, and what the shell and the service that sends the pictures tell
//! each other.

use std::fmt;
use std::str::FromStr;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The most characters of the name that a player gives to a browser.
pub const MAX_NAME: usize = 32;

/// The SHA-256 fingerprint of the certificate that a browser made for the
/// console, by which it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Fingerprint([u8; 32]);

#[derive(Debug, Error)]
#[error("a fingerprint is 32 bytes in hexadecimal, separated by colons")]
pub struct InvalidFingerprint;

impl From<[u8; 32]> for Fingerprint {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

/// As WebRTC writes it.
impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, byte) in self.0.iter().enumerate() {
            let separator = if index == 0 { "" } else { ":" };
            write!(f, "{separator}{byte:02X}")?;
        }
        Ok(())
    }
}

impl FromStr for Fingerprint {
    type Err = InvalidFingerprint;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = text
            .split(':')
            .map(|byte| match byte.as_bytes() {
                [high, low] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() => {
                    u8::from_str_radix(byte, 16).map_err(|_| InvalidFingerprint)
                }
                _ => Err(InvalidFingerprint),
            })
            .collect::<Result<Vec<_>, _>>()?;
        bytes.try_into().map(Self).map_err(|_| InvalidFingerprint)
    }
}

impl TryFrom<String> for Fingerprint {
    type Error = InvalidFingerprint;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Fingerprint> for String {
    fn from(fingerprint: Fingerprint) -> Self {
        fingerprint.to_string()
    }
}

/// What the browser runs on, by what it says of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserKind {
    Phone,
    Tablet,
    Computer,
}

/// A browser that the player added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Browser {
    pub key: Fingerprint,
    pub kind: BrowserKind,
    /// The one the player gave; none until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When it was connected last.
    #[serde(with = "unix_seconds")]
    pub last_seen: SystemTime,
}

mod unix_seconds {
    use std::time::{Duration, SystemTime};

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(time: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
        let since = time.duration_since(SystemTime::UNIX_EPOCH);
        serializer.serialize_u64(since.unwrap_or_default().as_secs())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SystemTime, D::Error> {
        // 32 bits reach the year 2106 and cannot overflow the clock.
        let seconds = u32::deserialize(deserializer)?;
        Ok(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.into()))
    }
}

/// The settings of the second screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondScreen {
    /// Whether the browsers added may show it. Nothing listens for them until
    /// there is one.
    pub on: bool,
    /// In the order they were added.
    pub browsers: Vec<Browser>,
}

impl Default for SecondScreen {
    fn default() -> Self {
        Self {
            on: true,
            browsers: Vec::new(),
        }
    }
}

/// What a browser needs to be added: it opens the address, and gives the
/// code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    /// The host and the port.
    pub address: String,
    /// Six digits.
    pub code: String,
}

impl Invitation {
    /// The address that the QR code holds. A browser keeps what follows the
    /// `#` to itself.
    pub fn link(&self) -> String {
        format!("http://{}/#{}", self.address, self.code)
    }
}

/// What the shell asks of the service, which runs only while a browser is
/// allowed or one is being added.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    /// The browsers that may show the second screen, in place of those before.
    /// One that connects and is not among them leaves.
    Allow(Vec<Fingerprint>),
    /// Lets one browser be added, by a new code. [`Event::Invited`] or
    /// [`Event::InvitationFailed`] answers it.
    Invite,
    /// The code is worth nothing any more, and a browser that it let in is
    /// forgotten unless it is allowed.
    Uninvite,
}

/// What the service tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Invited(Invitation),
    /// The service does not run, or has no address.
    InvitationFailed,
    /// Too many wrong codes ended the invitation.
    CodeSpent,
    /// A browser gave the code, which ends the invitation.
    Added {
        key: Fingerprint,
        kind: BrowserKind,
        at: SystemTime,
    },
    Connected(Fingerprint),
    Left {
        key: Fingerprint,
        at: SystemTime,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_reads_as_it_is_written() -> Result<(), InvalidFingerprint> {
        let fingerprint = Fingerprint::from(std::array::from_fn(|index| index as u8 * 8));
        let text = fingerprint.to_string();
        assert!(text.starts_with("00:08:10:"), "{text}");
        assert_eq!(text.parse::<Fingerprint>()?, fingerprint);
        for damaged in ["", "00:08", "+1:08", &text.replace(':', "")] {
            assert!(damaged.parse::<Fingerprint>().is_err(), "{damaged}");
        }
        Ok(())
    }
}
