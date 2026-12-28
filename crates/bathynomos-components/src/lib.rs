//! What the image is made of, each component with its licences and their texts
//! ([ADR 0039](../../../docs/adr/0039-licence-notices-from-the-build.md)). The build writes
//! the list (`cargo xtask licenses list`), and Settings > System > About shows it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The list, in the image.
pub const LIST: &str = "/usr/share/bathynomos/components.json";

/// Where the image has the texts.
pub const TEXTS_DIR: &str = "/usr/share/licenses";

/// The start of the name of a licence that SPDX does not list, such as that of a firmware.
pub const OWN_LICENSE: &str = "LicenseRef-";

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    /// Its project's name, or that of its package or crate.
    pub name: String,
    /// SPDX expressions, which all apply.
    pub licenses: Vec<String>,
    /// The files with its licences and notices, in [`TEXTS_DIR`]. Never empty.
    pub texts: Vec<PathBuf>,
}

impl Component {
    /// The content of each of its texts, whose files are in `directory`.
    pub fn read_texts(&self, directory: &Path) -> io::Result<Vec<String>> {
        self.texts
            .iter()
            .map(|text| fs::read(directory.join(text)).map(decode))
            .collect()
    }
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

/// The older texts that are not in UTF-8 are in Latin-1, whose bytes are the first
/// characters of Unicode.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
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

    #[test]
    fn texts_are_read_in_both_encodings() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        for (name, text) in [("new", "© Zoë".as_bytes()), ("old", b"\xa9 Zo\xeb")] {
            fs::create_dir(directory.path().join(name))?;
            fs::write(directory.path().join(name).join("LICENSE"), text)?;
            assert_eq!(component(name).read_texts(directory.path())?, ["© Zoë"]);
        }
        assert!(component("none").read_texts(directory.path()).is_err());
        Ok(())
    }
}
