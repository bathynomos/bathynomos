//! Reading the list of the plugins of a repository.

use std::collections::BTreeSet;
use std::env::consts;
use std::num::NonZeroU64;

use bathynomos_id::is_bidi_format;
use bathynomos_toml::read_toml;
use serde::Deserialize;

/// The name of the list, beside the archives.
pub const INDEX: &str = "plugins.toml";

/// Largest list, in bytes.
pub(crate) const INDEX_LIMIT: u64 = 1 << 20;

const FORMAT: i64 = 1;

/// Most characters of a text that the player reads.
const TEXT_LIMIT: usize = 60;

/// Largest archive, in bytes: what a plugin takes at most once unpacked.
const SIZE_LIMIT: u64 = 4 << 30;

const EXTENSION: &str = ".bathynomos-plugin";

/// Why a list cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("the list of plugins needs a newer version of the app")]
    NeedsNewer,
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Wrong(&'static str),
}

/// What a repository publishes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Index {
    /// Of the repository, as the player reads it.
    pub name: String,
    pub plugins: Vec<Listed>,
}

/// A plugin that a repository publishes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Whether it is for the system and the processor of this computer.
    pub runs: bool,
    /// The name of its archive.
    pub file: String,
    /// Of its archive, in bytes.
    pub size: u64,
    /// Of its archive, in lower case hexadecimal.
    pub sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    name: String,
    #[serde(default)]
    plugin: Vec<WrittenPlugin>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenPlugin {
    id: String,
    name: String,
    version: String,
    systems: Vec<String>,
    file: String,
    size: NonZeroU64,
    sha256: String,
}

impl Index {
    pub fn read(text: &str) -> Result<Self, IndexError> {
        let mut table = read_toml(text)?;
        match table.remove("format").and_then(|it| it.as_integer()) {
            Some(format) if format > FORMAT => return Err(IndexError::NeedsNewer),
            Some(FORMAT) => {}
            _ => return Err(IndexError::Wrong("`format` is not 1")),
        }
        let written: Written = table.try_into()?;
        require(is_text(&written.name), "`name` cannot be shown")?;
        let mut ids = BTreeSet::new();
        let here = format!("{}-{}", consts::OS, consts::ARCH);
        let mut plugins = Vec::new();
        for plugin in written.plugin {
            require(ids.insert(plugin.id.clone()), "two plugins have one `id`")?;
            require(
                is_text(&plugin.name) && is_text(&plugin.version),
                "the `name` or `version` of a plugin cannot be shown",
            )?;
            require(
                is_file(&plugin.file),
                "a `file` is not the name of an archive",
            )?;
            require(
                plugin.size.get() <= SIZE_LIMIT,
                "the `size` of a plugin is too large",
            )?;
            let digest = plugin.sha256.to_ascii_lowercase();
            require(
                digest.len() == 64 && digest.bytes().all(|it| it.is_ascii_hexdigit()),
                "a `sha256` is not 64 hexadecimal digits",
            )?;
            plugins.push(Listed {
                id: plugin.id,
                name: plugin.name,
                version: plugin.version,
                runs: plugin.systems.contains(&here),
                file: plugin.file,
                size: plugin.size.get(),
                sha256: digest,
            });
        }
        Ok(Self {
            name: written.name,
            plugins,
        })
    }
}

fn require(holds: bool, wrong: &'static str) -> Result<(), IndexError> {
    holds.then_some(()).ok_or(IndexError::Wrong(wrong))
}

fn is_text(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= TEXT_LIMIT
        && !text.contains(|c: char| c.is_control() || is_bidi_format(c))
}

/// Whether `name` is that of an archive, and can be a part of an address as it is.
fn is_file(name: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
    name.strip_suffix(EXTENSION)
        .is_some_and(|stem| !stem.is_empty() && stem.bytes().all(is_allowed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(change: (&str, &str)) -> String {
        let here = format!("{}-{}", consts::OS, consts::ARCH);
        let plugin = |id: &str, system: &str| {
            format!(
                "[[plugin]]\nid = \"{id}\"\nname = \"Zip archives\"\nversion = \"1.0\"\n\
                 systems = [\"{system}\"]\nfile = \"{id}.bathynomos-plugin\"\nsize = 9\n\
                 sha256 = \"{}\"\n",
                "AB".repeat(32)
            )
        };
        let (zip, other) = (plugin("zip", &here), plugin("other", "beos-m68k"));
        format!("format = 1\nname = \"Mine\"\n{zip}{other}").replace(change.0, change.1)
    }

    #[test]
    fn a_list_tells_which_plugins_run_here() -> Result<(), IndexError> {
        let index = Index::read(&list(("", "")))?;
        assert_eq!(index.name, "Mine");
        let runs: Vec<_> = index.plugins.iter().map(|it| it.runs).collect();
        assert_eq!(runs, [true, false]);
        assert_eq!(index.plugins[0].sha256, "ab".repeat(32));
        Ok(())
    }

    #[test]
    fn a_list_that_breaks_the_format_is_refused() {
        for change in [
            ("format = 1", "format = 0"),
            ("name = \"Mine\"", "name = \"\""),
            ("name = \"Mine\"", "name = \"\\u202Eeni\""),
            ("name = \"Mine\"", "name = \"Mine\"\nsigned = true"),
            ("\"other\"", "\"zip\""),
            ("zip.bathynomos-plugin", "../zip.bathynomos-plugin"),
            ("zip.bathynomos-plugin", ".bathynomos-plugin"),
            ("zip.bathynomos-plugin", "zip.exe"),
            ("size = 9", "size = 0"),
            ("size = 9", "size = 4294967297"),
            ("ABAB", "AB"),
        ] {
            assert!(Index::read(&list(change)).is_err(), "{change:?}");
        }
        let newer = Index::read(&list(("format = 1", "format = 2\nnew = 1")));
        assert!(matches!(newer, Err(IndexError::NeedsNewer)));
    }
}
