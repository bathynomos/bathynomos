//! What takes time, in threads of its own: looking for games, and making their packages.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use bathynomos_prepare::{
    FoundGame, Interrupt, Order, PackError, PackageError, Packer, PatchError, search,
};
use tracing::warn;

/// The programs and the lists that come with the app.
#[derive(Clone, Debug)]
pub struct Tools {
    /// The program that reads CHD files.
    pub disc_reader: PathBuf,
    /// The folder of the lists of titles.
    pub catalog: PathBuf,
}

/// A game to prepare, and what the player changed of it.
#[derive(Clone, Debug)]
pub struct Game {
    pub found: FoundGame,
    pub title: Option<String>,
    pub cover: Option<PathBuf>,
    pub patch: Option<PathBuf>,
}

/// Why something was not prepared, as the window says it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// It is damaged, or a file that goes with it is missing.
    Damaged,
    Encrypted,
    Unknown,
    Unreadable,
    Changed,
    AlreadyThere,
    SameGame,
    /// Its folder is to be copied as it is.
    TooManyFiles,
    NoTitle,
    Picture,
    WrongPatch,
    OutputInGame,
    NoRoom,
    NotWritten,
}

/// What a thread tells.
#[derive(Debug)]
pub enum Told {
    /// A game, with its picture.
    Found(Found),
    /// What looks like a game and cannot be one.
    Refused(String, Trouble),
    /// There is no more to find.
    Looked,
    /// The work on the game at this place begins.
    Started(usize),
    /// How much of this game is done, from 0 to 1.
    Done(f64),
    Packed,
    NotPacked(Trouble),
    /// All of them were dealt with, or the player stopped.
    Ended,
}

#[derive(Debug)]
pub struct Found {
    pub game: Box<FoundGame>,
    pub cover: Option<Vec<u8>>,
    /// Not one within the folder of another game, which the player may still want by itself.
    pub chosen: bool,
}

/// Looks for the games in `paths`.
pub fn look(
    paths: Vec<PathBuf>,
    tools: Tools,
    interrupt: Arc<Interrupt>,
    tell: impl Fn(Told) + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new().name("look".into()).spawn(move || {
        for path in &paths {
            look_in(path, &tools, &interrupt, &tell);
        }
        tell(Told::Looked);
    })?;
    Ok(())
}

fn look_in(path: &Path, tools: &Tools, interrupt: &Interrupt, tell: &impl Fn(Told)) {
    let name = || {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    match search(path, &tools.disc_reader, interrupt) {
        Ok(Some(found)) => {
            if found.games.is_empty() && found.refused.is_empty() && path.is_file() {
                tell(Told::Refused(name(), Trouble::Unknown));
            }
            let within = found.within.into_iter().map(|game| (game, false));
            let games = found.games.into_iter().map(|game| (game, true));
            for (game, chosen) in games.chain(within) {
                let cover = game.read_cover();
                tell(Told::Found(Found {
                    game: Box::new(game),
                    cover,
                    chosen,
                }));
            }
            for refused in found.refused {
                let name = refused.file.entry.unwrap_or(refused.file.file);
                tell(Told::Refused(name, source(refused.reason)));
            }
        }
        // The player stopped.
        Ok(None) => {}
        Err(error) => {
            warn!(path = %path.display(), %error, "cannot be read");
            tell(Told::Refused(name(), Trouble::Unreadable));
        }
    }
}

/// Makes the packages of `games` in the folder `output`.
pub fn prepare(
    games: Vec<Game>,
    output: PathBuf,
    tools: Tools,
    interrupt: Arc<Interrupt>,
    tell: impl Fn(Told) + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("prepare".into())
        .spawn(move || {
            let sources: Vec<_> = games.iter().map(|game| game.found.clone()).collect();
            let mut packer =
                Packer::new(&output, &tools.disc_reader, &tools.catalog, false, &sources);
            for (place, game) in games.iter().enumerate() {
                if interrupt.get().is_some() {
                    break;
                }
                tell(Told::Started(place));
                match make(&mut packer, game, &interrupt, &tell) {
                    Ok(()) => tell(Told::Packed),
                    Err(PackError::Stopped) => break,
                    Err(error) => {
                        warn!(title = game.found.title(), %error, "not prepared");
                        tell(Told::NotPacked(trouble(&error)));
                    }
                }
            }
            tell(Told::Ended);
        })?;
    Ok(())
}

fn make(
    packer: &mut Packer,
    game: &Game,
    interrupt: &Interrupt,
    tell: &impl Fn(Told),
) -> Result<(), PackError> {
    let mut told = 0;
    let mut progress = |done: u64, total: u64| {
        // The window has no use for more than a change that can be seen.
        let thousandths = done.saturating_mul(1000) / total.max(1);
        if thousandths != told {
            told = thousandths;
            tell(Told::Done(thousandths as f64 / 1000.0));
        }
    };
    let order = Order {
        game: &game.found,
        title: game.title.as_deref(),
        cover: game.cover.as_deref(),
        patch: game.patch.as_deref(),
    };
    match packer.pack(order, interrupt, &mut progress) {
        // The drive takes these as they are.
        Err(PackError::Installer | PackError::GoesWithAGame) => packer
            .copy(&game.found, interrupt, &mut progress)
            .map(|_| ()),
        packed => packed.map(|_| ()),
    }
}

fn source(reason: PackageError) -> Trouble {
    match reason {
        PackageError::Damaged => Trouble::Damaged,
        PackageError::Encrypted => Trouble::Encrypted,
        PackageError::Unreadable => Trouble::Unreadable,
        PackageError::NotRecognised | PackageError::NeedsNewerBathynomos => Trouble::Unknown,
    }
}

fn trouble(error: &PackError) -> Trouble {
    match error {
        PackError::Source(reason) => source(*reason),
        PackError::Game(_) => Trouble::Unreadable,
        PackError::Changed => Trouble::Changed,
        PackError::TooManyFiles => Trouble::TooManyFiles,
        PackError::NoTitle => Trouble::NoTitle,
        PackError::Cover(_) => Trouble::Picture,
        PackError::Patch(PatchError::Game(_)) => Trouble::Unreadable,
        PackError::Patch(PatchError::Output(error)) => output(error),
        PackError::Patch(_)
        | PackError::NotPatchable
        | PackError::CompressedDisc
        | PackError::InstallableTitle
        | PackError::GoesWithAGame
        | PackError::Installer => Trouble::WrongPatch,
        PackError::OutputInGame => Trouble::OutputInGame,
        PackError::Output(error) => output(error),
        PackError::NotReadBack | PackError::Stopped => Trouble::NotWritten,
        PackError::AlreadyThere(_) => Trouble::AlreadyThere,
        PackError::SameGame(_) => Trouble::SameGame,
    }
}

fn output(error: &io::Error) -> Trouble {
    match error.kind() {
        io::ErrorKind::StorageFull => Trouble::NoRoom,
        _ => Trouble::NotWritten,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::sync::mpsc;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn tools() -> Tools {
        Tools {
            disc_reader: PathBuf::from("none"),
            catalog: PathBuf::from("none"),
        }
    }

    /// What is told of the games in `folder`, until the end.
    fn looked_in(folder: &Path) -> Result<Vec<Told>, Box<dyn Error>> {
        let (tell, told) = mpsc::channel();
        look(
            vec![folder.to_owned()],
            tools(),
            Arc::default(),
            move |it| {
                // The test ended.
                let _ = tell.send(it);
            },
        )?;
        Ok(told.iter().collect())
    }

    /// What is told while `games` are prepared in `output`, until the end.
    fn prepared(
        games: Vec<Game>,
        output: &Path,
        interrupt: Interrupt,
    ) -> Result<Vec<Told>, Box<dyn Error>> {
        let (tell, told) = mpsc::channel();
        prepare(
            games,
            output.to_owned(),
            tools(),
            Arc::new(interrupt),
            move |it| {
                // The test ended.
                let _ = tell.send(it);
            },
        )?;
        Ok(told.iter().collect())
    }

    fn games(told: Vec<Told>) -> Vec<Game> {
        let found = told.into_iter().filter_map(|told| match told {
            Told::Found(found) => Some(Game {
                found: *found.game,
                title: None,
                cover: None,
                patch: None,
            }),
            _ => None,
        });
        found.collect()
    }

    #[test]
    fn games_are_found_and_prepared() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        fs::write(folder.path().join("Quest.gba"), b"quest")?;
        fs::write(folder.path().join("Star.gba"), b"star")?;
        fs::write(folder.path().join("noise.iso"), b"no disc")?;

        let told = looked_in(folder.path())?;
        assert!(matches!(told.last(), Some(Told::Looked)));
        let refused = told.iter().filter_map(|told| match told {
            Told::Refused(name, trouble) => Some((name.as_str(), *trouble)),
            _ => None,
        });
        assert_eq!(
            refused.collect::<Vec<_>>(),
            [("noise.iso", Trouble::Unknown)]
        );

        let mut games = games(told);
        assert_eq!(games.len(), 2);
        games[0].title = Some("The Long Quest".to_owned());
        let told = prepared(games.clone(), output.path(), Interrupt::new())?;
        let packed = told.iter().filter(|told| matches!(told, Told::Packed));
        assert_eq!(packed.count(), 2);
        assert!(matches!(told.last(), Some(Told::Ended)));
        assert_eq!(fs::read_dir(output.path())?.count(), 2);
        assert!(output.path().join("The Long Quest.bathynomos").is_file());

        let told = prepared(games, output.path(), Interrupt::new())?;
        let there = |told: &&Told| matches!(told, Told::NotPacked(Trouble::AlreadyThere));
        assert_eq!(told.iter().filter(there).count(), 2);
        Ok(())
    }

    #[test]
    fn nothing_is_prepared_once_the_player_stopped() -> TestResult {
        let folder = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        fs::write(folder.path().join("Quest.gba"), b"quest")?;
        let games = games(looked_in(folder.path())?);
        let interrupt = Interrupt::new();
        interrupt.stop();
        let told = prepared(games, output.path(), interrupt)?;
        assert!(matches!(told[..], [Told::Ended]));
        assert_eq!(fs::read_dir(output.path())?.count(), 0);
        Ok(())
    }
}
