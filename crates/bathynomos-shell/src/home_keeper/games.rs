//! The games of the other devices, for "All my games", and those that come from them.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use bathynomos_games::GameId;
use bathynomos_library::{self as library, CanRun, Error, Library};
use bathynomos_peer::{
    self as peer, CoverSize, GameKey, PublicKey, Request, TransferFailure, TransferState,
};
use bathynomos_save::Digest;
use futures_util::FutureExt as _;
use futures_util::future::join_all;
use tracing::{error, info, warn};

use super::{Answer, Keeper, device_id};
use crate::home_devices::{
    ElsewhereGame, ElsewherePlay, ElsewhereVersion, HomeTransfer, HomeTransferFailure,
    HomeTransferState, News, Report, Runs, VersionId,
};
use crate::io_priority;

/// What the keeper knows of the games of the home.
#[derive(Default)]
pub(super) struct Games {
    /// What the shell was told of last, by the ids of the games.
    elsewhere: Arc<[ElsewhereGame]>,
    /// Those asked for that did not come, in the order they were.
    coming: Vec<Coming>,
    /// Whether they wait for a program that uses the network.
    are_held: bool,
    /// The reading of the games of this console, while it goes on.
    reading: Option<Reading>,
}

struct Coming {
    key: GameKey,
    title: String,
    size: u64,
    received: u64,
    state: TransferState,
}

/// It stops once dropped.
struct Reading {
    is_stopped: Arc<AtomicBool>,
    /// Whether something changed since it began.
    is_outdated: bool,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }
}

impl<R: Fn(Report)> Keeper<R> {
    /// Works out what the other devices are told of the games of this console, which reads
    /// those that are new. The others wait for none of it.
    pub(super) fn read_games(&mut self) {
        if let Some(reading) = &mut self.games.reading {
            reading.is_outdated = true;
            return;
        }
        if self.program.is_none() {
            return;
        }
        let is_stopped = Arc::new(AtomicBool::new(false));
        let (library, stopped) = (Arc::clone(&self.library), Arc::clone(&is_stopped));
        let (sender, read) = async_channel::bounded(1);
        // A thread of its own: the disk serves whatever else reads it first.
        let started = thread::Builder::new()
            .name("home-games".into())
            .spawn(move || {
                if let Err(error) = io_priority::set_idle() {
                    warn!(%error, "the games are read as fast as a game that runs");
                }
                let is_changed = library.list_games(&|| stopped.load(Ordering::Relaxed));
                let is_changed = is_changed.unwrap_or_else(|error| {
                    error!(%error, "the other devices may not know the games of this console");
                    false
                });
                // The keeper may have ended.
                let _ = sender.try_send(is_changed);
            });
        if let Err(error) = started {
            error!(%error, "cannot read the games of this console");
            return;
        }
        let read = async move { Answer::GamesRead(read.recv().await.unwrap_or(false)) };
        self.awaited_answers.push(read.boxed());
        self.games.reading = Some(Reading {
            is_stopped,
            is_outdated: false,
        });
    }

    pub(super) fn games_read(&mut self, is_changed: bool) {
        if let Some(client) = self.client().filter(|_| is_changed) {
            client.changed();
        }
        let reading = self.games.reading.take();
        if reading.is_some_and(|reading| reading.is_outdated) {
            self.read_games();
        }
    }

    pub(super) fn stop_reading_games(&mut self) {
        self.games.reading = None;
    }

    /// Tells the shell which games the other devices have, if that changed.
    pub(super) fn tell_elsewhere(&mut self) {
        let games = match self.games_elsewhere() {
            Ok(games) => games,
            Err(error) => {
                error!(%error, "cannot read the games of the other devices");
                return;
            }
        };
        if *games != *self.games.elsewhere {
            self.games.elsewhere = Arc::clone(&games);
            self.tell(Report::Elsewhere(games));
        }
    }

    fn games_elsewhere(&self) -> Result<Arc<[ElsewhereGame]>, Error> {
        let runs = (self.runs)();
        let games = self
            .library
            .games_elsewhere(&|system| runs.contains(&system))?;
        let own = self.library.home_keys()?;
        let own_name = self.library.device_name()?;
        let shown = games.into_iter().map(|game| {
            let plays = game.plays.into_iter().map(|play| ElsewherePlay {
                player: play.profile,
                last: play.last,
                time: play.time,
                console: if own.contains(&play.console) {
                    own_name.clone()
                } else {
                    self.name_of(&play.console)
                },
            });
            ElsewhereGame {
                id: game.game,
                cover: game
                    .versions
                    .iter()
                    .find_map(|version| cover(&self.library, &version.key)),
                title: game.title,
                system: game.system,
                runs: match game.can_run {
                    CanRun::Yes => Runs::Yes,
                    CanRun::No => Runs::No,
                    CanRun::NeedsNewerVersion => Runs::WithNewerBathynomos,
                },
                plays: plays.collect(),
                versions: game.versions.iter().map(shown_version).collect(),
            }
        });
        Ok(shown.collect())
    }

    /// Asks the devices that answer for the full covers that are not here.
    pub(super) fn read_covers(&self, games: &[GameId]) {
        let Some(client) = self.client() else {
            return;
        };
        let asked = games.iter().filter_map(|game| {
            let (key, device) = self.online_version(game)?;
            let known = self.library.home_cover(&key, CoverSize::Full);
            if !matches!(known, Ok(None)) {
                return None;
            }
            let size = CoverSize::Full;
            Some(client.request(&device, Request::Cover { game: key, size }))
        });
        let asked: Vec<_> = asked.collect();
        if asked.is_empty() {
            return;
        }
        let came = join_all(asked).map(|answers| {
            let is_any = answers.iter().any(|answer| match answer {
                Ok(answer) => matches!(answer, peer::Answer::Bytes(_)),
                Err(error) => {
                    warn!(%error, "a cover does not come");
                    false
                }
            });
            Answer::CoversRead(is_any)
        });
        self.awaited_answers.push(came.boxed());
    }

    /// A version of `game` that a device which answers has, with that device.
    fn online_version(&self, game: &GameId) -> Option<(GameKey, PublicKey)> {
        let game = self.games.elsewhere.iter().find(|it| it.id == *game)?;
        game.versions.iter().find_map(|version| {
            let device = self.online_with(version)?;
            Some((key_of(game.id, version.id), device))
        })
    }

    fn online_with(&self, version: &ElsewhereVersion) -> Option<PublicKey> {
        let devices = version.devices.iter().map(|&device| super::key(device));
        devices
            .into_iter()
            .find(|device| self.online.contains(device))
    }

    /// Goes on with the games that were asked for. The program that brings them has just
    /// started.
    pub(super) fn go_on_with_games(&mut self) {
        let wanted = match self.library.wanted_games() {
            Ok(wanted) => wanted,
            Err(error) => {
                error!(%error, "cannot read which games were asked for");
                return;
            }
        };
        let games = &mut self.games;
        games.coming.retain(|coming| wanted.contains(&coming.key));
        for key in wanted {
            if games.coming.iter().all(|coming| coming.key != key) {
                games.coming.push(Coming::new(key, &games.elsewhere));
            }
        }
        if let Some(client) = self.client() {
            client.hold_games(self.games.are_held);
            for coming in &self.games.coming {
                if !matches!(coming.state, TransferState::Failed(_)) {
                    client.fetch(coming.key.clone());
                }
            }
        }
        self.tell_transfers();
    }

    pub(super) fn hold_games(&mut self, are_held: bool) {
        self.games.are_held = are_held;
        if let Some(client) = self.client() {
            client.hold_games(are_held);
        }
    }

    pub(super) fn fetch(&mut self, game: GameId, version: VersionId) {
        let key = key_of(game, version);
        match self.library.want_game(&key) {
            Ok(true) => {}
            result => {
                error!(%game, ?result, "a game is not asked for");
                self.tell(Report::News(News::NotChanged));
                self.tell_transfers();
                return;
            }
        }
        let coming = Coming::new(key.clone(), &self.games.elsewhere);
        match self.coming(&key) {
            Some(known) => known.state = coming.state,
            None => self.games.coming.push(coming),
        }
        if let Some(client) = self.client() {
            client.fetch(key);
            // A device that is off gives it once it hears of it.
            client.changed();
        }
        self.tell_transfers();
    }

    pub(super) fn stop_fetching(&mut self, game: GameId, version: VersionId) {
        let key = key_of(game, version);
        if let Err(error) = self.library.unwant_game(&key) {
            error!(%game, %error, "a game is still asked for");
            self.tell(Report::News(News::NotChanged));
            return;
        }
        if let Some(client) = self.client() {
            client.stop_fetching(key.clone(), true);
            client.changed();
        }
        self.games.coming.retain(|coming| coming.key != key);
        self.tell_transfers();
    }

    fn coming(&mut self, key: &GameKey) -> Option<&mut Coming> {
        let mut coming = self.games.coming.iter_mut();
        coming.find(|coming| coming.key == *key)
    }

    pub(super) fn game_moves(&mut self, key: &GameKey, state: TransferState) {
        let Some(coming) = self.coming(key) else {
            // The player gave it up, or it came another way.
            return;
        };
        if let TransferState::Copying { received, size, .. } = state {
            (coming.received, coming.size) = (received, size);
        }
        if state == TransferState::Done {
            match self.library.game(&key.game) {
                Ok(Some(game)) => {
                    info!(game = %key.game, "a game came from another device");
                    self.games.coming.retain(|coming| coming.key != *key);
                    self.tell(Report::Arrived(Box::new(game)));
                    // What was played of it elsewhere counts here.
                    self.tell(Report::PlayersChanged);
                    self.tell_elsewhere();
                }
                result => {
                    error!(game = %key.game, ?result, "a game that came is not in the library");
                    if let Some(coming) = self.coming(key) {
                        coming.state = TransferState::Failed(TransferFailure::Failed);
                    }
                }
            }
        } else {
            coming.state = state;
        }
        self.tell_transfers();
    }

    pub(super) fn tell_transfers(&self) {
        let games = &self.games;
        let transfers = games.coming.iter().map(|coming| {
            let elsewhere = games.elsewhere.iter().find(|it| it.id == coming.key.game);
            let version = version_id(&coming.key);
            let listed = elsewhere.and_then(|game| {
                let mut versions = game.versions.iter();
                versions.find(|it| it.id == version)
            });
            let online = listed.and_then(|version| self.online_with(version));
            let last = listed.and_then(|version| version.devices.first());
            let from = match &coming.state {
                TransferState::Copying { from, .. } => Some(*from),
                _ => online.or(last.map(|&device| super::key(device))),
            };
            HomeTransfer {
                game: coming.key.game,
                version,
                title: coming.title.clone(),
                cover: elsewhere.and_then(|game| game.cover.clone()),
                size: coming.size,
                received: coming.received,
                from: from.map_or_else(String::new, |from| self.name_of(&from)),
                state: match &coming.state {
                    TransferState::Waiting if online.is_some() => HomeTransferState::Queued,
                    TransferState::Waiting => HomeTransferState::WaitingForDevice,
                    TransferState::Copying { .. } => HomeTransferState::Copying,
                    TransferState::Installing | TransferState::Done => {
                        HomeTransferState::Installing
                    }
                    TransferState::Failed(why) => HomeTransferState::Failed(match why {
                        TransferFailure::NoRoom => HomeTransferFailure::NoRoom,
                        TransferFailure::Gone => HomeTransferFailure::Gone,
                        TransferFailure::Refused
                        | TransferFailure::Damaged
                        | TransferFailure::Failed => HomeTransferFailure::Failed,
                    }),
                },
            }
        });
        self.tell(Report::Transfers(transfers.collect()));
    }
}

impl Coming {
    fn new(key: GameKey, elsewhere: &[ElsewhereGame]) -> Self {
        let game = elsewhere.iter().find(|game| game.id == key.game);
        let version = game.and_then(|game| {
            let mut versions = game.versions.iter();
            versions.find(|version| version.id == version_id(&key))
        });
        Self {
            title: game.map_or_else(String::new, |game| game.title.clone()),
            size: version.map_or(0, |version| version.size),
            received: 0,
            state: TransferState::Waiting,
            key,
        }
    }
}

/// The best cover of a game that is here.
fn cover(library: &Library, key: &GameKey) -> Option<PathBuf> {
    let sizes = [CoverSize::Full, CoverSize::Small].into_iter();
    sizes
        .map(|size| library.home_cover(key, size))
        .find_map(|cover| {
            cover
                .inspect_err(|error| warn!(%error, "cannot read a cover"))
                .ok()
                .flatten()
        })
}

fn shown_version(version: &library::ElsewhereVersion) -> ElsewhereVersion {
    ElsewhereVersion {
        id: version_id(&version.key),
        size: version.size,
        added: UNIX_EPOCH + Duration::from_secs(u64::try_from(version.added).unwrap_or(0)),
        devices: version.devices.iter().map(device_id).collect(),
    }
}

fn version_id(key: &GameKey) -> VersionId {
    VersionId(*key.version.as_bytes())
}

fn key_of(game: GameId, version: VersionId) -> GameKey {
    GameKey {
        game,
        version: Digest::from_bytes(version.0),
    }
}
