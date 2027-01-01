//! The processors that programs are built for.

use serde::de::value::{Error, StrDeserializer};
use serde::{Deserialize, Serialize};

/// A processor that BathynomOS runs on, by the name that Rust gives its architecture.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Processor {
    #[serde(rename = "x86_64")]
    X86_64,
    Aarch64,
}

impl Processor {
    /// The one of this console.
    pub const HERE: Self = if cfg!(target_arch = "aarch64") {
        Self::Aarch64
    } else {
        Self::X86_64
    };

    /// The one that a recipe names `name`.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::deserialize(StrDeserializer::<Error>::new(name)).ok()
    }
}
