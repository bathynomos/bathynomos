//! Moves games between the console and the drives for games: the transfer that
//! asks for it, and the copy, once the transfer has its turn
//! ([ADR 0057](../../../docs/adr/0057-games-on-a-second-drive.md)).

use std::fs;
use std::sync::Arc;

use bathynomos_games::GameId;
use bathynomos_library::{
    Carrier, Error, Game, GamesDriveId, Interrupt, Library, MoveEnd, Need, Place, Transfer,
    TransferFailure, TransferProgress, TransferRequest,
};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::state::{Input, TransferStep, TransferStopped};
use crate::transfers::Origin;

/// What the transfer of a game asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub game: GameId,
    pub from: Place,
}

/// A [`Move`] as the library keeps it.
#[derive(Serialize, Deserialize)]
struct Subject {
    game: String,
    /// None for the console.
    from_drive: Option<String>,
}

impl Move {
    /// None for a transfer that moves no game.
    pub fn of(transfer: &Transfer) -> Option<Self> {
        let subject: Subject = serde_json::from_str(&transfer.subject).ok()?;
        let from = match subject.from_drive {
            Some(drive) => Place::Drive(drive.parse::<GamesDriveId>().ok()?),
            None => Place::Console,
        };
        Some(Self {
            game: subject.game.parse().ok()?,
            from,
        })
    }

    pub fn subject(self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&Subject {
            game: self.game.to_string(),
            from_drive: match self.from {
                Place::Console => None,
                Place::Drive(id) => Some(id.to_string()),
            },
        })
    }
}

/// Why a game does not move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotMoved {
    NoRoom,
    /// Its files cannot be read, or one of the places went.
    Unreadable,
}

/// Asks for the transfer that moves a game to `to`.
pub fn ask(library: &Library, id: GameId, to: Place) -> Input {
    match request(library, id, to) {
        Ok(Some(transfer)) => Input::TransferAdded(transfer),
        Ok(None) => Input::NotMoved(id, NotMoved::NoRoom),
        Err(error) => {
            error!(game = %id, %error, "cannot ask for a game to move");
            Input::NotMoved(id, NotMoved::Unreadable)
        }
    }
}

/// None when the game does not fit.
fn request(
    library: &Library,
    id: GameId,
    to: Place,
) -> bathynomos_library::Result<Option<Transfer>> {
    let game = library.game(&id)?.ok_or(Error::NotInLibrary)?;
    let moved = Move {
        game: id,
        from: game.place,
    };
    let cover = game.cover.as_ref().and_then(|cover| {
        fs::read(cover)
            .inspect_err(|error| warn!(game = %id, %error, "cannot read the cover of a game"))
            .ok()
    });
    let size = library.move_size(&id, to)?;
    let request = TransferRequest {
        title: game.title,
        cover,
        origin: String::new(),
        subject: moved.subject().map_err(|error| Error::Io(error.into()))?,
        carrier: Carrier::Drive,
        resumable: false,
        place: to,
        size: size.bytes,
        room: size.room,
    };
    library.add_transfer(&request, &[])
}

/// Moves the games that the player asked to move, and has another origin bring
/// the rest.
pub struct Moves<O> {
    library: Arc<Library>,
    others: O,
}

impl<O> Moves<O> {
    pub fn new(library: Arc<Library>, others: O) -> Self {
        Self { library, others }
    }

    fn carry(
        &self,
        moved: Move,
        transfer: &Transfer,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Game, TransferStopped> {
        let room = transfer.progress.received + transfer.progress.to_write;
        let progress = |copied, _| {
            tell(TransferStep::Progress(TransferProgress {
                received: copied,
                to_write: room.saturating_sub(copied),
            }));
        };
        let end = self
            .library
            .move_game(&moved.game, transfer.place, interrupt, progress);
        match end {
            MoveEnd::Moved(game) => Ok(game),
            MoveEnd::DriveAway => Err(TransferStopped::Needs(Need::GamesDrive)),
            MoveEnd::NotEnoughSpace => {
                Err(TransferStopped::Failed(TransferFailure::NotEnoughSpace))
            }
            MoveEnd::Stopped | MoveEnd::NotMoved => {
                Err(TransferStopped::Failed(TransferFailure::CannotPrepare))
            }
        }
    }
}

impl<O: Origin> Origin for Moves<O> {
    fn bring(
        &self,
        transfer: &Transfer,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Game, TransferStopped> {
        match Move::of(transfer) {
            Some(moved) => self.carry(moved, transfer, interrupt, tell),
            None => self.others.bring(transfer, interrupt, tell),
        }
    }

    /// A copy that ends deletes what it wrote.
    fn discard(&self, transfer: &Transfer) {
        if Move::of(transfer).is_none() {
            self.others.discard(transfer);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::error::Error;
    use std::fs::File;
    use std::path::Path;

    use bathynomos_games::SystemId;
    use bathynomos_library::DISC_READER;
    use tempfile::TempDir;

    use super::*;

    type TestResult<T = ()> = Result<T, Box<dyn Error>>;

    const DRIVE: GamesDriveId = GamesDriveId::from_bytes([1; 16]);

    /// Brings nothing.
    struct Nothing;

    impl Origin for Nothing {
        fn bring(
            &self,
            _: &Transfer,
            _: &Interrupt,
            _: &dyn Fn(TransferStep),
        ) -> Result<Game, TransferStopped> {
            Err(TransferStopped::OriginGone)
        }

        fn discard(&self, _: &Transfer) {}
    }

    /// A library with one game, on the console, and a drive for games that is connected.
    fn console() -> TestResult<(TempDir, Arc<Library>, Game)> {
        let dir = tempfile::tempdir()?;
        for name in ["usb", "drive"] {
            fs::create_dir(dir.path().join(name))?;
        }
        fs::write(dir.path().join("usb/Quest.gba"), "quest")?;
        let library = Library::open(
            &dir.path().join("library"),
            &dir.path().join("catalog"),
            Path::new(DISC_READER),
        )?;
        let drive = dir.path().join("drive");
        library.add_drive(&DRIVE, &File::open(&drive)?, "A drive", 1_000)?;
        library.connect_drive(&DRIVE, &drive, File::open(&drive)?)?;
        let interrupt = Interrupt::new();
        let found = library
            .scan(
                &[dir.path().join("usb")],
                &[SystemId::Gba],
                &interrupt,
                |_| {},
            )?
            .ok_or("interrupted")?;
        library.import(&found.games, Place::Console, &interrupt, |_| {});
        let game = library.games()?.pop().ok_or("no game")?;
        Ok((dir, Arc::new(library), game))
    }

    fn asked(library: &Library, id: GameId, to: Place) -> TestResult<Transfer> {
        match ask(library, id, to) {
            Input::TransferAdded(transfer) => Ok(transfer),
            other => Err(format!("{other:?}").into()),
        }
    }

    #[test]
    fn a_transfer_moves_the_game_that_it_was_asked_for() -> TestResult {
        let (_dir, library, game) = console()?;
        let transfer = asked(&library, game.id, Place::Drive(DRIVE))?;
        let moved = Move {
            game: game.id,
            from: Place::Console,
        };
        assert_eq!(Move::of(&transfer), Some(moved));
        assert_eq!(transfer.title, game.title);

        let moves = Moves::new(Arc::clone(&library), Nothing);
        let told = RefCell::new(None);
        let end = moves.bring(&transfer, &Interrupt::new(), &|step| {
            told.replace(Some(step));
        });
        let there = library.game(&game.id)?.ok_or("no game")?;
        assert_eq!(there.place, Place::Drive(DRIVE));
        assert_eq!(end, Ok(there));
        let Some(TransferStep::Progress(progress)) = told.into_inner() else {
            return Err("no progress".into());
        };
        assert_eq!(progress.received, game.size);

        let back = asked(&library, game.id, Place::Console)?;
        assert_eq!(
            Move::of(&back).map(|moved| moved.from),
            Some(Place::Drive(DRIVE))
        );
        library.disconnect_drive(&DRIVE);
        assert_eq!(
            moves.bring(&back, &Interrupt::new(), &|_| {}),
            Err(TransferStopped::Needs(Need::GamesDrive))
        );
        Ok(())
    }

    #[test]
    fn a_game_that_is_not_there_is_refused() -> TestResult {
        let (_dir, library, _) = console()?;
        let gone = GameId::of_recipe("example-quest");
        assert_eq!(
            ask(&library, gone, Place::Drive(DRIVE)),
            Input::NotMoved(gone, NotMoved::Unreadable)
        );
        Ok(())
    }

    #[test]
    fn another_transfer_is_left_to_its_origin() -> TestResult {
        let (_dir, library, game) = console()?;
        let transfer = Transfer {
            subject: "{}".to_owned(),
            ..asked(&library, game.id, Place::Drive(DRIVE))?
        };
        let moves = Moves::new(library, Nothing);
        assert_eq!(
            moves.bring(&transfer, &Interrupt::new(), &|_| {}),
            Err(TransferStopped::OriginGone)
        );
        Ok(())
    }
}
