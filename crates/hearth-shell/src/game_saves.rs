//! The copies of saves that an open app has
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md)).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hearth_games::{GameId, LentSaves, ProfileId, SystemId};
use hearth_library::Library;

/// What the app sees, in the directory that the library fills.
const LENT_GAMES: &str = "games";

/// Where an app that a profile opened has its copies, in `lent`: a shell that starts while it
/// is open finds them there.
pub fn copies_of(lent: &Path, app: &GameId, profile: &ProfileId) -> PathBuf {
    lent.join(format!("{profile}-{app}"))
}

/// Copies the saves that `profile` gave to `app`, which is about to open, to `copies`.
pub fn lend(
    library: &Library,
    app: &GameId,
    profile: &ProfileId,
    systems: &[SystemId],
    copies: &Path,
) -> hearth_library::Result<LentSaves> {
    take_away(copies)?;
    let files = library.lend_saves(app, profile, systems, copies)?;
    Ok(LentSaves {
        directory: copies.join(LENT_GAMES),
        files,
    })
}

/// Deletes the copies of an app that ended.
pub fn take_away(copies: &Path) -> io::Result<()> {
    match fs::remove_dir_all(copies) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs::File;
    use std::io::Write as _;

    use hearth_library::{DISC_READER, Interrupt, Place};
    use tempfile::TempDir;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// An app that works with the saves of games.
    const BOXES: &str = r#"
format = 1
id = "example-boxes"
revision = 1
type = "app"
title = "Example Boxes"
version = "1.0"
licence = "MIT"
sources = "https://boxes.example/sources"
build = "official"
exec = ["{program}/boxes"]

[game_saves]
systems = ["gba"]

[[download]]
url = "https://boxes.example/boxes"
size = 5
sha256 = "ac1a1c7143cb2199eb400993a5db42bc2f6d98f6769bb696d04b48d84c68a56f"
kind = "file"
name = "boxes"
"#;

    /// A library with a profile, and the app on a drive.
    struct Bench {
        dir: TempDir,
        library: Library,
        profile: ProfileId,
    }

    impl Bench {
        fn new() -> TestResult<Self> {
            let dir = tempfile::tempdir()?;
            let library = Library::open(
                &dir.path().join("library"),
                &dir.path().join("catalog"),
                Path::new(DISC_READER),
            )?;
            let profile = library.create_profile("")?.id;
            Ok(Self {
                dir,
                library,
                profile,
            })
        }

        fn install(&self) -> TestResult<GameId> {
            let drive = self.dir.path().join("drive");
            fs::create_dir(&drive)?;
            fs::write(drive.join("boxes"), "quest")?;
            let recipe = File::create(drive.join("boxes.hearth-recipe"))?;
            let mut archive = ZipWriter::new(recipe);
            archive.start_file("recipe.toml", SimpleFileOptions::default())?;
            archive.write_all(BOXES.as_bytes())?;
            archive.finish()?;
            let interrupt = Interrupt::new();
            let found = self
                .library
                .scan(&[drive], &[SystemId::Native], &interrupt, |_| {})?
                .ok_or("interrupted")?;
            let [recipe] = &found.recipes[..] else {
                return Err("one recipe expected".into());
            };
            let app = self
                .library
                .install_program(recipe, &BTreeMap::new(), Place::Console, &interrupt, |_| {})
                .map_err(|error| format!("{error:?}"))?;
            Ok(app.id)
        }

        fn lent(&self) -> PathBuf {
            self.dir.path().join("lent")
        }
    }

    #[test]
    fn an_app_opens_with_new_copies() -> TestResult {
        let bench = Bench::new()?;
        let app = bench.install()?;
        let copies = copies_of(&bench.lent(), &app, &bench.profile);
        let left = copies.join("left");
        fs::create_dir_all(&copies)?;
        fs::write(&left, "")?;
        let lent = lend(
            &bench.library,
            &app,
            &bench.profile,
            &[SystemId::Gba],
            &copies,
        )?;
        assert!(!left.exists());
        assert!(lent.directory.is_dir());
        assert!(lent.files.is_empty());
        take_away(&copies)?;
        assert!(!copies.exists());
        take_away(&copies)?;
        Ok(())
    }
}
