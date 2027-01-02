//! The covers that the player chooses, from a drive that is a directory.

use std::fs;
use std::path::{Path, PathBuf};

use bathynomos_games::{GameId, SystemId};
use bathynomos_library::{DISC_READER, GameTypes, Interrupt, Library, Place, read_picture};
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The headers of a PNG image, all the library reads of a cover.
fn png(side: u8) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0\
                    \0\0\0\0IDAT\0\0\0\0"
        .to_vec();
    png[19] = side;
    png
}

struct Console {
    dir: TempDir,
    library: Library,
    game: GameId,
}

impl Console {
    /// With a game that came with a cover.
    fn new() -> TestResult<Self> {
        let dir = tempfile::tempdir()?;
        let drive = dir.path().join("drive");
        fs::create_dir(&drive)?;
        fs::write(drive.join("Night Orchard.gba"), b"game")?;
        fs::write(drive.join("Night Orchard.png"), png(1))?;
        let library = open(dir.path())?;
        import(&library, &drive, Place::Console)?;
        let game = library.games()?.first().ok_or("no game")?.id;
        Ok(Self { dir, library, game })
    }

    fn reopened(self) -> TestResult<Self> {
        drop(self.library);
        let library = open(self.dir.path())?;
        Ok(Self { library, ..self })
    }

    /// The picture that shows the game.
    fn picture(&self) -> TestResult<Vec<u8>> {
        let game = self.library.game(&self.game)?.ok_or("no game")?;
        Ok(fs::read(game.picture().ok_or("no picture")?)?)
    }

    fn chosen_files(&self) -> TestResult<Vec<PathBuf>> {
        let files = fs::read_dir(self.dir.path().join("data/library/chosen-covers"))?;
        Ok(files
            .map(|file| Ok(file?.path()))
            .collect::<std::io::Result<_>>()?)
    }
}

fn open(dir: &Path) -> TestResult<Library> {
    let library = Library::open(
        &dir.join("data"),
        &dir.join("catalog"),
        Path::new(DISC_READER),
    )?;
    Ok(library)
}

fn import(library: &Library, drive: &Path, place: Place) -> TestResult {
    let types = GameTypes::known(&[SystemId::Gba]);
    let contents = library
        .scan(&[drive.to_owned()], &types, &Interrupt::new(), |_| {})?
        .ok_or("interrupted")?;
    let report = library.import(&contents.games, place, &Interrupt::new(), |_| {});
    assert!(report.not_imported.is_empty());
    Ok(())
}

#[test]
fn a_chosen_cover_shows_until_the_game_has_its_own_again() -> TestResult {
    let console = Console::new()?;
    assert_eq!(console.picture()?, png(1));
    assert!(console.library.choose_cover(&console.game, Some(&png(2)))?);
    assert!(console.library.choose_cover(&console.game, Some(&png(3)))?);
    assert_eq!(console.picture()?, png(3));
    assert_eq!(console.chosen_files()?.len(), 1);

    let console = console.reopened()?;
    assert_eq!(console.picture()?, png(3));
    import(
        &console.library,
        &console.dir.path().join("drive"),
        Place::Console,
    )?;
    assert_eq!(console.picture()?, png(3), "the same game again");

    assert!(console.library.choose_cover(&console.game, None)?);
    assert_eq!(console.picture()?, png(1));
    assert!(console.chosen_files()?.is_empty());
    Ok(())
}

#[test]
fn what_cannot_be_a_cover_changes_nothing() -> TestResult {
    let console = Console::new()?;
    assert!(console.library.choose_cover(&console.game, Some(&png(2)))?);
    for picture in [&b"no picture"[..], &png(0)] {
        assert!(!console.library.choose_cover(&console.game, Some(picture))?);
    }
    assert_eq!(console.picture()?, png(2));
    Ok(())
}

#[test]
fn a_chosen_cover_goes_with_its_game() -> TestResult {
    let console = Console::new()?;
    assert!(console.library.choose_cover(&console.game, Some(&png(2)))?);
    assert!(console.library.remove(&console.game, |_| {})?);
    assert!(console.chosen_files()?.is_empty());
    assert!(
        console
            .library
            .choose_cover(&console.game, Some(&png(2)))
            .is_err()
    );
    import(
        &console.library,
        &console.dir.path().join("drive"),
        Place::Console,
    )?;
    assert_eq!(console.picture()?, png(1));
    Ok(())
}

#[test]
fn a_chosen_cover_goes_with_a_game_whose_files_are_gone() -> TestResult {
    let console = Console::new()?;
    assert!(console.library.choose_cover(&console.game, Some(&png(2)))?);
    let games = console.dir.path().join("data/library/games");
    fs::remove_dir_all(games.join(console.game.to_string()))?;
    let console = console.reopened()?;
    assert!(console.chosen_files()?.is_empty());

    let root = tempfile::tempdir()?;
    let drive = "0c2ff6b7-4b1c-4e1a-9d2e-1f0a5c3b7d90".parse()?;
    let library = &console.library;
    let directory = fs::File::open(root.path())?;
    assert!(library.add_drive(&drive, &directory, "Fast 1 TB", 1_000)?);
    assert!(library.connect_drive(&drive, root.path(), directory)?);
    import(
        library,
        &console.dir.path().join("drive"),
        Place::Drive(drive),
    )?;
    assert!(library.choose_cover(&console.game, Some(&png(2)))?);
    library.disconnect_drive(&drive);
    assert_eq!(console.picture()?, png(2));
    assert!(library.forget_drive(&drive)?);
    assert!(console.chosen_files()?.is_empty());
    Ok(())
}

#[test]
fn what_a_crash_left_of_a_choice_is_deleted() -> TestResult {
    let console = Console::new()?;
    assert!(console.library.choose_cover(&console.game, Some(&png(2)))?);
    let chosen = console.chosen_files()?;
    let [chosen] = &chosen[..] else {
        return Err("one file".into());
    };
    fs::write(chosen.with_file_name("left.png"), png(3))?;
    let console = console.reopened()?;
    assert_eq!(&console.chosen_files()?, std::slice::from_ref(chosen));
    assert_eq!(console.picture()?, png(2));
    Ok(())
}

#[test]
fn the_pictures_named_after_the_game_come_first() -> TestResult {
    let console = Console::new()?;
    let dir = tempfile::tempdir()?;
    let put = |path: &str, bytes: &[u8]| {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap_or(dir.path()))?;
        fs::write(path, bytes)
    };
    put("Another.png", &png(1))?;
    put("art/night_orchard (USA).PNG", &png(1))?;
    put("art/My Night, Orchard 2.png", &png(1))?;
    put("Nightly Orchard.png", &png(1))?;
    put("Chosen.png", &png(2))?;
    put("Night Orchard.txt", b"text")?;
    put("Night Orchard.jpg", b"not a picture")?;
    put(".hidden/Night Orchard.png", &png(1))?;
    std::os::unix::fs::symlink("Another.png", dir.path().join("Link.png"))?;
    assert!(console.library.choose_cover(&console.game, Some(&png(2)))?);

    let mounts = [dir.path().to_owned()];
    let shown = |interrupt: &Interrupt| {
        let mut shown = Vec::new();
        let listed = (console.library).show_pictures(&console.game, &mounts, interrupt, |path| {
            shown.extend(
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned()),
            );
        });
        listed.map(|()| shown)
    };
    assert_eq!(
        shown(&Interrupt::new())?,
        [
            "My Night, Orchard 2.png",
            "night_orchard (USA).PNG",
            "Another.png",
            "Nightly Orchard.png"
        ]
    );
    let interrupt = Interrupt::new();
    interrupt.stop();
    assert!(shown(&interrupt)?.is_empty());
    assert_eq!(read_picture(&dir.path().join("Another.png")), Some(png(1)));
    assert_eq!(read_picture(&dir.path().join("Night Orchard.jpg")), None);
    Ok(())
}
