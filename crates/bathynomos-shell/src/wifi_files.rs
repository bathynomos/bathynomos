//! Whether the Wi-Fi of the machine lacks the files that only ChromeOS has, which the system
//! tells with a file ([ADR 0068](../../../docs/adr/0068-the-wifi-firmware-of-a-chromebook.md)).

use std::path::Path;

use tracing::error;

use crate::files;
use crate::state::Input;

/// Where the system tells it.
pub const DIRECTORY: &str = "/run/bathynomos-wifi";
/// In the directory: there while the files are missing.
const LACKS_FILES: &str = "lacks-files";

/// Reports it at once, and after each change.
pub async fn watch(directory: &Path, report: impl Fn(Input)) {
    let path = directory.join(LACKS_FILES);
    let followed = files::follow(&path, || report(Input::WifiLacksFiles(path.exists()))).await;
    if let Err(error) = followed {
        error!("cannot follow whether the Wi-Fi has its files: {error:#}");
    }
}
