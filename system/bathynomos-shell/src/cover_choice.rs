//! Finds the pictures that the player chooses a cover from, and keeps the one chosen
//! ([ADR 0101](../../../docs/adr/0101-the-cover-a-player-chooses.md)).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_channel::Receiver;
use bathynomos_games::GameId;
use bathynomos_library::{Game, Interrupt, Library, read_picture};
use futures_util::future;
use tracing::{error, info};

use crate::throttle::Throttle;

/// How often the pictures found are told.
const TOLD_EVERY: Duration = Duration::from_millis(300);

/// Tells a look for pictures from those before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LookId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    /// Looks for the pictures for a game in the drives mounted there, in place of any look
    /// before. [`Report::Found`] answers it as they come, then [`Report::Looked`].
    Look {
        look: LookId,
        game: GameId,
        mounts: Vec<PathBuf>,
    },
    /// The page closed.
    Stop,
    /// Gives a game this picture, or its own cover again. [`Report::Chosen`] answers it.
    Choose {
        game: GameId,
        picture: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// More pictures.
    Found(LookId, Vec<PathBuf>),
    /// There are no more.
    Looked(LookId),
    /// The game with its cover; none when it could not take it.
    Chosen(GameId, Option<Box<Game>>),
}

/// Serves commands until the channel closes.
pub async fn serve(
    library: Arc<Library>,
    commands: Receiver<Command>,
    report: impl Fn(Report) + Clone + Send + 'static,
) {
    // One choice after the other: a slow drive must not have an older one win.
    let (choices, chosen) = async_channel::unbounded::<(GameId, Option<PathBuf>)>();
    let choosing = async {
        while let Ok((game, picture)) = chosen.recv().await {
            let library = Arc::clone(&library);
            let chosen =
                blocking::unblock(move || choose(&library, &game, picture.as_deref())).await;
            report(Report::Chosen(game, chosen.map(Box::new)));
        }
    };
    let serving = async {
        let mut under_way: Option<Arc<Interrupt>> = None;
        while let Ok(command) = commands.recv().await {
            let look = match command {
                Command::Choose { game, picture } => {
                    let _ = choices.try_send((game, picture));
                    continue;
                }
                Command::Look { look, game, mounts } => Some((look, game, mounts)),
                Command::Stop => None,
            };
            if let Some(before) = under_way.take() {
                before.stop();
            }
            if let Some((look, game, mounts)) = look {
                let interrupt = Arc::new(Interrupt::new());
                under_way = Some(Arc::clone(&interrupt));
                let (library, report) = (Arc::clone(&library), report.clone());
                blocking::unblock(move || {
                    find(&library, look, &game, &mounts, &interrupt, report);
                })
                .detach();
            }
        }
        choices.close();
    };
    future::join(serving, choosing).await;
}

fn find(
    library: &Library,
    look: LookId,
    game: &GameId,
    mounts: &[PathBuf],
    interrupt: &Interrupt,
    report: impl Fn(Report),
) {
    let mut throttle = Throttle::new(TOLD_EVERY);
    let mut found = Vec::new();
    let shown = library.show_pictures(game, mounts, interrupt, |picture| {
        found.push(picture);
        if throttle.ready() {
            report(Report::Found(look, std::mem::take(&mut found)));
        }
    });
    if let Err(error) = shown {
        error!(%game, %error, "cannot look for pictures");
    }
    if !found.is_empty() {
        report(Report::Found(look, found));
    }
    report(Report::Looked(look));
}

fn choose(library: &Library, game: &GameId, picture: Option<&Path>) -> Option<Game> {
    let bytes = match picture {
        Some(picture) => Some(read_picture(picture)?),
        None => None,
    };
    let chosen = library.choose_cover(game, bytes.as_deref());
    let chosen = chosen.and_then(|taken| if taken { library.game(game) } else { Ok(None) });
    match chosen {
        Ok(chosen) => {
            info!(%game, own = picture.is_none(), "cover chosen");
            chosen
        }
        Err(error) => {
            error!(%game, %error, "cannot give a game its cover");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use bathynomos_games::SystemId;
    use bathynomos_library::{DISC_READER, GameTypes, Place};

    /// The headers of a PNG image, all the library reads of a cover.
    const PICTURE: &[u8] =
        b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0\
                             \0\0\0\0IDAT\0\0\0\0";

    #[test]
    fn a_picture_of_a_drive_becomes_the_cover_of_a_game() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let drive = dir.path().join("drive");
        fs::create_dir(&drive)?;
        fs::write(drive.join("Night Orchard.gba"), b"game")?;
        let library = Arc::new(Library::open(
            &dir.path().join("data"),
            &dir.path().join("catalog"),
            Path::new(DISC_READER),
        )?);
        let mounts = vec![drive.clone()];
        let found = library
            .scan(
                &mounts,
                &GameTypes::known(&[SystemId::Gba]),
                &Interrupt::new(),
                |_| {},
            )?
            .ok_or("interrupted")?;
        library.import(&found.games, Place::Console, &Interrupt::new(), |_| {});
        let game = library.games()?.first().ok_or("no game")?.id;
        let picture = drive.join("Picture.png");
        fs::write(&picture, PICTURE)?;
        fs::write(drive.join("Damaged.png"), b"damaged")?;

        let (commands, receiver) = async_channel::unbounded();
        let (reports, reported) = async_channel::unbounded();
        let look = LookId(1);
        commands.try_send(Command::Look { look, game, mounts })?;
        let served = serve(Arc::clone(&library), receiver, move |report| {
            let _ = reports.try_send(report);
        });
        let asked = async {
            assert_eq!(
                reported.recv().await?,
                Report::Found(look, vec![picture.clone()])
            );
            assert_eq!(reported.recv().await?, Report::Looked(look));
            for (chosen, taken) in [
                (Some(drive.join("Damaged.png")), false),
                (Some(picture), true),
                (None, true),
            ] {
                let is_picture = chosen.is_some();
                commands.try_send(Command::Choose {
                    game,
                    picture: chosen,
                })?;
                let Report::Chosen(of, changed) = reported.recv().await? else {
                    return Err("no answer".into());
                };
                assert_eq!((of, changed.is_some()), (game, taken));
                let shows = changed.is_some_and(|game| game.picture().is_some());
                assert_eq!(shows, is_picture && taken);
            }
            commands.close();
            Ok::<_, Box<dyn std::error::Error>>(())
        };
        let (asked, ()) = async_io::block_on(future::join(asked, served));
        asked
    }
}
