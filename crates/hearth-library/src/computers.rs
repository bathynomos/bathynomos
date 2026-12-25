//! The computers of the player whose games are played on the console
//! ([ADR 0066](../../../docs/adr/0066-games-of-a-computer.md)).

use std::fmt;
use std::net::SocketAddr;
use std::str::FromStr;

use uuid::{Uuid, Variant, Version};

/// The id of a paired computer, which names its directory: random, and never given again.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComputerId(Uuid);

impl ComputerId {
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for ComputerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.simple().fmt(f)
    }
}

impl fmt::Debug for ComputerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ComputerId({self})")
    }
}

#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[error("invalid computer id {0:?}: a random UUID in 32 lowercase hexadecimal digits expected")]
pub struct InvalidComputerId(pub String);

impl FromStr for ComputerId {
    type Err = InvalidComputerId;

    /// Accepts only what `Display` writes, so that an id has one directory name.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::try_parse(s)
            .ok()
            .filter(|id| {
                id.get_version() == Some(Version::Random)
                    && id.get_variant() == Variant::RFC4122
                    && id.simple().to_string() == s
            })
            .map(Self)
            .ok_or_else(|| InvalidComputerId(s.to_owned()))
    }
}

/// A computer that the console is paired with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PairedComputer {
    pub id: ComputerId,
    pub name: String,
    /// Where it last answered.
    pub address: SocketAddr,
    /// Whether the console knows how to wake it.
    pub can_be_woken: bool,
}
