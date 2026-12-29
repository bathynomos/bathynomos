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
        digest_among(console, &[(name, content)])
    }

    /// The digest of the first of these files, which are in one directory.
    fn digest_among(console: Console, files: &[(&str, &[u8])]) -> io::Result<Option<String>> {
        let name = files[0].0;
        let directory = env::temp_dir().join(format!("digest-{}-{name}", process::id()));
        fs::create_dir_all(&directory)?;
        for (name, content) in files {
            fs::write(directory.join(name), content)?;
        }
        let digest = digest(console, &directory.join(name));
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
    fn a_sheet_leads_to_the_program_of_its_disc() -> io::Result<()> {
        const SECTOR: usize = 2048;
        const ROOT: u8 = 18;
        const PROGRAM: u8 = 19;
        let mut program = vec![7; SECTOR];
        program[..8].copy_from_slice(b"PS-X EXE");
        program[28..32].fill(0);
        // A file system of ISO 9660 with one file.
        let mut disc = vec![0; SECTOR * 20];
        let volume = &mut disc[SECTOR * 16..];
        volume[..6].copy_from_slice(b"\x01CD001");
        volume[156 + 2] = ROOT;
        volume[156 + 11] = 8; // 2,048 bytes
        let file = &mut disc[SECTOR * usize::from(ROOT)..];
        file[0] = 42;
        file[2] = PROGRAM;
        file[11] = 8;
        file[32] = 9;
        file[33..42].copy_from_slice(b"PSX.EXE;1");
        disc[SECTOR * usize::from(PROGRAM)..].copy_from_slice(&program);
        let sheet = b"FILE \"a disc.bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n";

        let found = digest_among(
            Console::PlayStation,
            &[("a disc.cue", sheet), ("a disc.bin", &disc)],
        )?;
        // That of the name of the program and of what it holds.
        let expected = [b"PSX.EXE", &program[..]].concat();
        assert!(found.is_some());
        assert_eq!(
            found,
            digest_of(Console::GameBoyAdvance, "expected.gba", &expected)?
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
