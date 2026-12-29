//! The content file of a game of a computer (`protocols/engine-manifest.md`).

use std::fs;
use std::path::Path;

use anyhow::Context as _;
use serde::Deserialize;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    /// The id of the computer.
    pub computer: String,
    /// The number of the game there, when it was added.
    pub number: u32,
    pub title: String,
}

impl Content {
    pub fn read(path: &Path) -> anyhow::Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("{} is malformed", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_content_file_names_a_computer_and_a_game() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("game.toml");
        fs::write(
            &path,
            "computer = \"a1\"\nnumber = 881448767\ntitle = \"Rocket League\"\n",
        )?;
        let expected = Content {
            computer: "a1".to_owned(),
            number: 881_448_767,
            title: "Rocket League".to_owned(),
        };
        assert_eq!(Content::read(&path)?, expected);
        fs::write(&path, "computer = \"a1\"\ntitle = \"Rocket League\"\n")?;
        assert!(Content::read(&path).is_err());
        Ok(())
    }
}
