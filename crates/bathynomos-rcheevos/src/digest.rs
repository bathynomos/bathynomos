//! The digest by which the service knows a game.

#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use crate::memory::Console;

/// The digits of a digest.
const DIGITS: usize = 32;

unsafe extern "C" {
    fn rc_hash_generate_from_file(digest: *mut c_char, console: u32, path: *const c_char) -> c_int;
}

/// The digest of the game in the file at `path`, whose name gives its format: a sheet leads to
/// the files of its disc, beside it. None for a file that cannot be read, or in a form that
/// `rcheevos` does not know.
pub fn digest(console: Console, path: &Path) -> Option<String> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut digest = [0u8; DIGITS + 1];
    // SAFETY: the path ends with a zero, and there is room for the digits and for theirs.
    let found = unsafe {
        rc_hash_generate_from_file(digest.as_mut_ptr().cast(), console as u32, path.as_ptr())
    };
    (found != 0)
        .then(|| String::from_utf8(digest[..DIGITS].to_vec()).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, io, process};

    use super::*;

    /// The digest of a file with this name and this content.
    fn digest_of(console: Console, name: &str, content: &[u8]) -> io::Result<Option<String>> {
        let directory = env::temp_dir().join(format!("digest-{}-{name}", process::id()));
        fs::create_dir_all(&directory)?;
        let path = directory.join(name);
        fs::write(&path, content)?;
        let digest = digest(console, &path);
        fs::remove_dir_all(&directory)?;
        Ok(digest)
    }

    #[test]
    fn a_cartridge_is_known_by_its_content() -> io::Result<()> {
        // The MD5 of "abc".
        let expected = "900150983cd24fb0d6963f7d28e17f72";
        let digest = digest_of(Console::GameBoyAdvance, "a game.gba", b"abc")?;
        assert_eq!(digest.as_deref(), Some(expected));
        Ok(())
    }

    #[test]
    fn the_header_of_a_copier_changes_nothing() -> io::Result<()> {
        let game = vec![7; 0x8000];
        let copied = [vec![1; 512], game.clone()].concat();
        let digest = digest_of(Console::SuperNintendo, "game.sfc", &game)?;
        assert!(digest.is_some());
        assert_eq!(
            digest,
            digest_of(Console::SuperNintendo, "copied.sfc", &copied)?
        );
        Ok(())
    }

    #[test]
    fn a_file_that_is_no_disc_has_no_digest() -> io::Result<()> {
        for name in ["disc.iso", "disc.cue", "disc.chd", "disc.gdi"] {
            for console in [Console::PlayStation, Console::Dreamcast, Console::Psp] {
                assert_eq!(digest_of(console, name, &[1; 5_000])?, None, "{name}");
            }
        }
        assert_eq!(digest(Console::Wii, Path::new("/nowhere.iso")), None);
        Ok(())
    }
}
