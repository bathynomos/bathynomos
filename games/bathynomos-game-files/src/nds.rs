//! The names in a game of the Nintendo DS: those of its banner, which the menu of the console
//! shows with its icon.

use std::fs::File;
use std::path::Path;

use crate::files::read_exactly;
use crate::own_names::{OwnNames, text};
use crate::package::{self, PackageError};

/// Where the header of a cartridge says that its banner is.
const BANNER: u64 = 0x68;
/// Where the names start in a banner, and the length of one, in UTF-16.
const NAMES: u64 = 0x240;
const NAME: usize = 0x100;
/// Their languages, in order. The last ones are only in banners of these versions or later.
const LANGUAGES: [(&str, u16); 8] = [
    ("ja", 1),
    ("en", 1),
    ("fr", 1),
    ("de", 1),
    ("it", 1),
    ("es", 1),
    ("zh-CN", 2),
    ("ko", 3),
];

/// The names of the game in the file at `path`, which has none when it has no banner.
pub fn own_names(path: &Path) -> Result<OwnNames, PackageError> {
    let file = File::open(path).map_err(package::from_io)?;
    let banner = u32::from_le_bytes(read_exactly(&file, BANNER)?);
    if banner == 0 {
        return Ok(OwnNames::default());
    }
    let banner = u64::from(banner);
    let version = u16::from_le_bytes(read_exactly(&file, banner)?);
    let mut names = Vec::new();
    for (place, (language, since)) in (0..).zip(LANGUAGES) {
        if version >= since {
            let name: [u8; NAME] = read_exactly(&file, banner + NAMES + place * NAME as u64)?;
            names.push((language, without_maker(&text(&name))));
        }
    }
    Ok(OwnNames::new(names))
}

/// A name is one or two lines, then that of the maker.
fn without_maker(name: &str) -> String {
    let lines: Vec<_> = name
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    match &lines[..] {
        [name @ .., _maker] if !name.is_empty() => name.join(" "),
        _ => lines.join(" "),
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;

    use super::*;

    /// A cartridge with a banner of this `version`, which has these names in these places.
    fn cartridge(version: u16, names: &[(usize, &str)]) -> Vec<u8> {
        const AT: usize = 0x200;
        let mut cartridge = vec![0; AT + NAMES as usize + 8 * NAME];
        cartridge[BANNER as usize..][..4].copy_from_slice(&(AT as u32).to_le_bytes());
        cartridge[AT..][..2].copy_from_slice(&version.to_le_bytes());
        for (place, name) in names {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            cartridge[AT + NAMES as usize + place * NAME..][..name.len()].copy_from_slice(&name);
        }
        cartridge
    }

    #[test]
    fn the_names_are_those_of_the_banner_without_the_maker() -> Result<(), Box<dyn Error>> {
        let file = tempfile::NamedTempFile::new()?;
        let names = [
            (1, "Star Quest\nNight Race\nMaker"),
            (2, "Quête\nMaker"),
            (7, "x"),
        ];
        fs::write(file.path(), cartridge(1, &names))?;
        let own = own_names(file.path())?;
        assert_eq!(own.spoken("en"), Some("Star Quest Night Race"));
        assert_eq!(own.spoken("fr"), Some("Quête"));
        assert_eq!(own.spoken("ko"), Some("Star Quest Night Race"));

        fs::write(file.path(), cartridge(3, &[(7, "탐험")]))?;
        assert_eq!(own_names(file.path())?.spoken("ko"), Some("탐험"));

        fs::write(file.path(), vec![0; 0x200])?;
        assert_eq!(own_names(file.path())?, OwnNames::default());
        fs::write(file.path(), &cartridge(1, &names)[..0x300])?;
        assert!(own_names(file.path()).is_err());
        Ok(())
    }
}
