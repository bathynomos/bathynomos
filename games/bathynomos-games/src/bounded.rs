//! Reading the manifests of engines within bounds.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use crate::manifest::ManifestError;

/// Largest manifest of an engine, in bytes.
const MANIFEST_LIMIT: u64 = 64 * 1024;

/// The text of the manifest of an engine in the file at `path`, within its limit.
pub(crate) fn read_manifest_file(path: &Path) -> Result<String, ManifestError> {
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(MANIFEST_LIMIT + 1).read_to_string(&mut text))
        .map_err(|error| ManifestError::Unreadable(error.to_string()))?;
    if text.len() as u64 > MANIFEST_LIMIT {
        return Err(ManifestError::Syntax(format!(
            "it is over {MANIFEST_LIMIT} bytes"
        )));
    }
    Ok(text)
}
