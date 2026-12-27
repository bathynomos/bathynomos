//! The profiles of `alsa-ucm-conf`, which tell the sound server what a sound card can play on,
//! how to switch it there, and which control says that something is plugged in.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

/// Where the package keeps its profiles.
const DIR: &str = "usr/share/alsa/ucm2";

/// The lengths that Linux cuts the names of a sound card to.
const DRIVER_LENGTH: usize = 15;
const NAME_LENGTH: usize = 31;

/// The profiles, by the names of the directory and of the file that a card is looked for in.
pub struct Profiles(HashMap<(String, String), Profile>);

/// What a profile says of the outputs of a card. Its conditions are not evaluated: it has
/// all that one of them may bring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Profile {
    pub speakers: bool,
    pub headphones: bool,
    /// It names the control that tells whether headphones are plugged in.
    pub jack: bool,
    /// It includes a file that does not exist, so the sound server cannot use it.
    broken: bool,
}

impl Profiles {
    /// Reads the profiles of the packages unpacked in `packages`.
    pub fn read(packages: &Path) -> Result<Self> {
        let root = packages.join(DIR);
        let mut profiles = HashMap::new();
        for path in entries(&root.join("conf.d"))?
            .iter()
            .map(|driver| entries(driver))
            .collect::<Result<Vec<_>>>()?
            .concat()
        {
            let driver = path.parent().and_then(Path::file_name);
            if let (Some(driver), Some(name)) = (driver, path.file_stem()) {
                let names = [driver, name].map(|name| name.to_string_lossy().into_owned());
                profiles.insert(names.into(), Profile::read(&root, &path)?);
            }
        }
        ensure!(!profiles.is_empty(), "no profile in {}", root.display());
        Ok(Self(profiles))
    }

    /// The profile of the card `name` of the driver `driver`, looked for as `ucm.conf` does
    /// with the patches of `image/arm64/alsa-ucm-conf`.
    pub fn find(&self, driver: &str, name: &str) -> Option<Profile> {
        let driver = driver_field(driver);
        let named = |name: &str| self.0.get(&(driver.clone(), name.to_owned())).copied();
        [name, cut(name, NAME_LENGTH), &driver]
            .into_iter()
            .find_map(named)
            .filter(|profile| !profile.broken)
    }
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    fs::read_dir(dir)
        .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect())
        .with_context(|| format!("cannot list {}", dir.display()))
}

impl Profile {
    /// Reads the profile that starts at `path`, in the profiles of `root`.
    fn read(root: &Path, path: &Path) -> Result<Self> {
        let mut profile = Self::default();
        let mut seen = BTreeSet::new();
        let mut next = vec![path.to_owned()];
        while let Some(path) = next.pop() {
            // A file is named from the directory of the real one, not from that of a link.
            let Ok(path) = path.canonicalize() else {
                profile.broken = true;
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let text = fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let dir = path.parent().context("no directory")?;
            for file in profile.add(&text) {
                next.push(match file.strip_prefix('/') {
                    Some(file) => root.join(file),
                    None => dir.join(file),
                });
            }
        }
        Ok(profile)
    }

    /// Adds what `text`, one of the files of the profile, says, and returns the files it
    /// includes.
    fn add<'a>(&mut self, text: &'a str) -> Vec<&'a str> {
        let mut included = Vec::new();
        let mut headphones = false;
        for line in text.lines().map(str::trim_start) {
            if let Some((_, device)) = line.split_once("SectionDevice.\"") {
                headphones = device.starts_with("Headphone");
                self.headphones |= headphones;
                self.speakers |= device.starts_with("Speaker");
            } else if line.starts_with("JackControl ") {
                self.jack |= headphones;
            } else if !line.starts_with('#')
                && let Some((key, file)) = line.split_once("File \"")
                && (key.is_empty() || key.ends_with('.'))
                && let Some((file, _)) = file.split_once('"')
                && !file.contains("${")
            {
                included.push(file);
            }
        }
        included
    }
}

/// The driver of a card as programs see it: `mt8183_mt6358_t` for
/// `mt8183_mt6358_ts3a227_max98357`.
pub fn driver_field(driver: &str) -> String {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    cut(driver, DRIVER_LENGTH)
        .chars()
        .map(|c| if allowed(c) { c } else { '_' })
        .collect()
}

fn cut(text: &str, length: usize) -> &str {
    &text[..text.floor_char_boundary(length)]
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_profile_is_found_by_the_names_of_the_card_as_linux_cuts_them() -> Result<()> {
        let packages = tempfile::tempdir()?;
        let ucm = packages.path().join(DIR);
        assert!(Profiles::read(packages.path()).is_err());
        for (path, content) in [
            (
                "Maker/tablet/tablet.conf",
                "SectionUseCase.\"HiFi\" {\n\tFile \"HiFi.conf\"\n}\n# File \"none.conf\"\n\
                 Include.codec.File \"/codecs/${var:codec}.conf\"\n",
            ),
            (
                "Maker/tablet/HiFi.conf",
                "SectionDevice.\"Headphones\" {\n\tValue {\n\t\tJackControl \"Headphone Jack\"\n",
            ),
            (
                "conf.d/maker_card_with/Broken.conf",
                "SectionDevice.\"Speaker\" {\n}\nInclude.codec.File \"/none.conf\"\n",
            ),
            (
                "conf.d/maker_card_with/A tablet.conf",
                "SectionDevice.\"Speaker\" {\n}\nSectionDevice.\"Headphones\" {\n}\n\
                 SectionDevice.\"Headset\" {\n\tJackControl \"Headset Mic Jack\"\n",
            ),
        ] {
            let path = ucm.join(path);
            fs::create_dir_all(path.parent().context("no parent")?)?;
            fs::write(path, content)?;
        }
        symlink(
            "../../Maker/tablet/tablet.conf",
            ucm.join("conf.d/maker_card_with/maker_card_with.conf"),
        )?;

        let profiles = Profiles::read(packages.path())?;
        let by_driver = Profile {
            speakers: false,
            headphones: true,
            jack: true,
            broken: false,
        };
        let by_name = Profile {
            speakers: true,
            headphones: true,
            jack: false,
            broken: false,
        };
        for (driver, name, expected) in [
            ("maker,card with a name", "A tablet", Some(by_name)),
            ("maker,card with a name", "Another", Some(by_driver)),
            ("maker,card with a name", "Broken", None),
            ("maker,card", "A tablet", None),
        ] {
            assert_eq!(profiles.find(driver, name), expected, "{driver} {name}");
        }
        Ok(())
    }
}
