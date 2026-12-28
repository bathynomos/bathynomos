//! What the image is made of, each component with its licences and their texts
//! ([ADR 0039](../../../docs/adr/0039-licence-notices-from-the-build.md)). The build writes
//! the list (`cargo xtask licenses list`), and Settings > System > About shows it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The list, in the image.
pub const LIST: &str = "/usr/share/bathynomos/components.json";

/// The start of the name of a licence that SPDX does not list, such as that of a firmware.
pub const OWN_LICENSE: &str = "LicenseRef-";

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    /// Its project's name, or that of its package or crate.
    pub name: String,
    /// SPDX expressions, which all apply.
    pub licenses: Vec<String>,
    /// The files with its licences and notices, in `/usr/share/licenses`. Never empty.
    pub texts: Vec<PathBuf>,
}

/// The components that the file `list` names, sorted by name.
pub fn read(list: &Path) -> io::Result<Vec<Component>> {
    Ok(serde_json::from_slice(&fs::read(list)?)?)
}

/// Writes `components` in the file `list`, sorted by name.
pub fn write(mut components: Vec<Component>, list: &Path) -> io::Result<()> {
    components.sort_by_cached_key(|component| {
        let name = component.name.to_lowercase();
        (name, component.texts.clone())
    });
    fs::write(list, serde_json::to_vec(&components)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn component(name: &str) -> Component {
        Component {
            name: name.to_owned(),
            licenses: vec!["MIT".to_owned()],
            texts: vec![Path::new(name).join("LICENSE")],
        }
    }

    #[test]
    fn the_list_is_sorted_whatever_the_case() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let list = directory.path().join("components.json");
        write(["zlib", "Qt", "mesa"].map(component).to_vec(), &list)?;
        assert_eq!(read(&list)?, ["mesa", "Qt", "zlib"].map(component));
        Ok(())
    }
}
