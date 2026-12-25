//! The saves of games as Hearth keeps them, for the engine that writes them and the library
//! that compares and replaces them.

use std::fs::File;
use std::path::Path;

use anyhow::Context as _;

pub mod container;

/// Makes `dir`'s entries durable.
pub fn sync_dir(dir: &Path) -> anyhow::Result<()> {
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .with_context(|| format!("cannot sync {}", dir.display()))
}
