//! Serves the pages of the stores, off the UI thread: asks them for the games of the account,
//! for the transfer of one, and removes them
//! ([ADR 0063](../../../docs/adr/0063-stores-installed-apart.md)).

use std::fmt;
use std::sync::Arc;

use hearth_games::{GameId, Pace, ProfileId};
use hearth_library::{InStore, Library, Place as GamesPlace, StoreError, StoreGame, Transfer};
use tracing::{error, info, warn};

use crate::state::Input;

/// A store is asked by the id of its recipe.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    /// Reads what the console keeps of the account of the store that has this program.
    Read(GameId),
    /// Asks a store for the games of its account.
    List {
        store: String,
        language: String,
    },
    /// Asks for the transfer that brings a game.
    Bring {
        game: InStore,
        title: String,
        /// The address of its cover.
        cover: Option<String>,
        language: String,
        place: GamesPlace,
    },
    /// Asks for the transfer that brings the version that its store has now of a game of the
    /// console.
    Update {
        game: GameId,
        title: String,
    },
    /// Sends the saves of the games that ended since the last time.
    SendSaves {
        language: String,
    },
    /// Signs in with what the page of the store gave.
    SignIn {
        store: String,
        code: Code,
        profile: ProfileId,
        language: String,
    },
    SignOut {
        store: String,
        language: String,
    },
    /// Its transfers are removed already.
    Remove {
        store: String,
        language: String,
    },
}

/// What the page of a store gave. It signs in: it stays out of what is printed.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Code(pub String);

/// A store is told by the id of its program, a game by the one it has in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    Known(GameId, Known),
    /// The page of the store gave what signs in.
    SignedIn(GameId, Known),
    Listed(GameId, Result<Arc<[Offer]>, StoreError>),
    /// The game, and its title.
    NotBrought(GameId, String, NotBrought),
    NotSignedIn(GameId, StoreError),
    /// The account stays.
    NotSignedOut(GameId),
    Removed(GameId),
    NotRemoved(GameId),
}

/// What the console keeps of a store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// The id of its recipe.
    pub store: String,
    /// None while nobody is signed in.
    pub account: Option<Account>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    /// None before the store told them.
    pub games: Option<Arc<[Offer]>>,
}

/// A game of the account that the console can run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Offer {
    /// The one it has in the library, once it is there.
    pub id: GameId,
    pub game: StoreGame,
}

impl fmt::Debug for Code {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Code(..)")
    }
}

/// Why a game is not in the list of transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotBrought {
    NoRoom,
    /// The storage cannot be written, or its drive has gone.
    Failed,
}

/// Those of `games` that have a version for Windows, by their titles.
fn offers(store: &str, games: Vec<StoreGame>) -> Arc<[Offer]> {
    let playable = games.into_iter().filter(|game| game.is_playable);
    let mut offers: Vec<_> = playable
        .map(|game| Offer {
            id: GameId::of_store(store, &game.id),
            game,
        })
        .collect();
    offers.sort_by_cached_key(|offer| (offer.game.title.to_lowercase(), offer.id));
    offers.into()
}

/// Serves commands until the channel closes.
pub async fn serve<R>(library: Arc<Library>, commands: async_channel::Receiver<Command>, report: R)
where
    R: Fn(Input) + Clone + Send + 'static,
{
    while let Ok(command) = commands.recv().await {
        let (library, report) = (Arc::clone(&library), report.clone());
        blocking::unblock(move || {
            if let Some(told) = answer(&library, command) {
                report(told);
            }
        })
        .detach();
    }
}

fn answer(library: &Library, command: Command) -> Option<Input> {
    let pace = || Pace::Run;
    let report =
        match command {
            Command::Read(program) => {
                let store = library.store_of(&program);
                let store = store.inspect_err(|error| error!(%error, "cannot read a store"));
                Report::Known(program, known(library, store.ok()??))
            }
            Command::List { store, language } => {
                let listed = library.list_store(&store, &language, &pace);
                let listed = listed
                .map(|games| offers(&store, games))
                .inspect(|games| {
                    info!(store, games = games.len(), "a store lists the games of the account");
                })
                .inspect_err(
                    |error| warn!(store, %error, "a store does not list the games of the account"),
                );
                Report::Listed(GameId::of_recipe(&store), listed)
            }
            Command::Bring {
                game,
                title,
                cover,
                language,
                place,
            } => {
                let asked = bring(library, &game, &title, cover.as_deref(), &language, place);
                return Some(told_of(game.id(), title, asked));
            }
            Command::Update { game, title } => {
                let asked = library.ask_store_to_update(&game);
                return Some(told_of(game, title, asked));
            }
            Command::SendSaves { language } => {
                if let Err(error) = library.send_store_saves(&language, &pace) {
                    error!(%error, "cannot send the saves of the games of stores");
                }
                return None;
            }
            Command::SignIn {
                store,
                code: Code(code),
                profile,
                language,
            } => {
                let program = GameId::of_recipe(&store);
                match library.sign_in_store(&store, &code, profile, &language, &pace) {
                    Ok(_) => Report::SignedIn(program, known(library, store)),
                    Err(error) => {
                        warn!(store, %error, "cannot sign in to a store");
                        Report::NotSignedIn(program, error)
                    }
                }
            }
            Command::SignOut { store, language } => {
                let program = GameId::of_recipe(&store);
                match library.sign_out_store(&store, &language, &pace) {
                    Ok(()) => Report::Known(program, known(library, store)),
                    Err(error) => {
                        warn!(store, %error, "cannot sign out of a store");
                        Report::NotSignedOut(program)
                    }
                }
            }
            Command::Remove { store, language } => {
                let program = GameId::of_recipe(&store);
                match library.remove_store(&store, &language, &pace) {
                    Ok(_) => Report::Removed(program),
                    Err(error) => {
                        error!(store, %error, "cannot remove a store");
                        Report::NotRemoved(program)
                    }
                }
            }
        };
    Some(Input::Store(report))
}

/// The transfer that was asked for the game of this title, or why there is none.
fn told_of(game: GameId, title: String, asked: hearth_library::Result<Option<Transfer>>) -> Input {
    let why = match asked {
        Ok(Some(transfer)) => return Input::TransferAdded(transfer),
        Ok(None) => NotBrought::NoRoom,
        Err(error) => {
            error!(%error, "cannot ask for a game of a store");
            NotBrought::Failed
        }
    };
    Input::Store(Report::NotBrought(game, title, why))
}

fn known(library: &Library, store: String) -> Known {
    let account = library.store_account(&store).map(|signed_in| Account {
        name: signed_in.account.name,
        games: (library.known_store_games(&store)).map(|games| offers(&store, games)),
    });
    Known { store, account }
}

/// None when nothing fits at `place`.
fn bring(
    library: &Library,
    game: &InStore,
    title: &str,
    cover: Option<&str>,
    language: &str,
    place: GamesPlace,
) -> hearth_library::Result<Option<Transfer>> {
    // Only the one that its page showed: nothing waits for another server.
    let cover = cover.and_then(|address| {
        let cover = library.store_cover(&game.store, address, &|| true);
        cover.unwrap_or_else(|error| {
            warn!(%error, "a game of a store comes without its cover");
            None
        })
    });
    library.ask_store_for(game, title, cover, language, place)
}
