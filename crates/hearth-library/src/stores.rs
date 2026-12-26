//! Asking the program of a store (`protocols/store.md`): the requests, what may go on at the
//! same time, and the limits of what a game may write.
//!
//! What a store answers comes from outside: [`answers`] reads it, and nothing of it is used
//! unchecked.

mod account;
mod answers;
mod copies;
mod library;
mod saves;

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use hearth_games::Pace;
use serde::Serialize;
use serde_json::{Value, json};
use tracing::{info, warn};

pub use account::SignedIn;
use answers::{Answers, Refusal};
pub use answers::{
    ArgumentTemplate, SaveFolder, SaveRoot, StoreAccount, StoreAddOn, StoreGame, StoreInstall,
    StoreProgram, StoreSave, StoreToken,
};
pub(crate) use library::pace;
pub use library::{FromStore, InStore, StorePlayer, StoreStart, StoreTransferProgress};
pub use saves::{ChosenSave, DifferentSaves, StoreSaves};

use crate::library::{Error, remove_tree};
use crate::limits;
use crate::overlay;
use crate::places::Place;
use crate::tree::{self, Unreadable};

/// Where the program finds the directory of the request.
const REQUEST: &str = "/run/hearth/request";

/// What the program of a store keeps, in the directory of the store.
const STATE_DIR: &str = "state";

/// The parts of the directory of an installation: the files of the game, and what the program
/// notes of them.
const GAME: &str = "game";
const RECORD: &str = "record";

/// What the kernel keeps beside [`GAME`] while it holds the changes of an update.
const WORK: &str = "game.work";

/// The files of an updated game, those that did not change being links to its older version's.
const UPDATED: &str = "updated";

/// The file, in the directory of a start, that proves the ownership of a game.
const PROOF: &str = "proof";

/// Bytes that an installation writes at most beside what it said: its notes.
const NOTES_LIMIT: u64 = 64 * 1024 * 1024;

/// Largest proof of the ownership of a game, in bytes.
const PROOF_LIMIT: u64 = 1024 * 1024;

/// How long a store may take over a request: a program that hangs would keep the others from
/// their turn. One about a save moves files, whose size nobody tells.
const PATIENCE: Duration = Duration::from_secs(2 * 60);
const SAVE_PATIENCE: Duration = Duration::from_secs(10 * 60);

/// Between two looks at whether the turn of a request has come.
const TURN_INTERVAL: Duration = Duration::from_millis(100);

/// How many times in a row an installation may need a new session without getting further.
/// The first session was about to end; the second one brings something, or the store is wrong.
const FRUITLESS_LIMIT: u32 = 2;

/// Between two measures of what an installation wrote, which may be thousands of files.
const MEASURE_INTERVAL: Duration = Duration::from_secs(10);

/// Runs the programs of stores, apart from the console.
pub trait StoreRunner: Send + Sync {
    /// Has a program answer one request, to its end, and calls `answered` with each line.
    /// Looks at `pace` every tenth of a second, and does what it says.
    fn ask(
        &self,
        question: StoreQuestion<'_>,
        answered: &mut dyn FnMut(&[u8]),
        pace: &dyn Fn() -> Pace,
    ) -> Result<(), StoreNotRun>;
}

/// One request to a store.
#[derive(Clone, Copy)]
pub struct StoreQuestion<'a> {
    /// The recipe of the store, in the directory of what is installed.
    pub content: &'a Path,
    pub content_dir: &'a Path,
    /// The directory of what the store keeps.
    pub state_dir: &'a Path,
    /// The directory of the request.
    pub request_dir: &'a Path,
    /// The files of the game that the request updates. The program finds them in the directory
    /// of the game, where only what it changes is written: they stay as they are.
    pub updated: Option<&'a Path>,
    /// What the program reads. It can hold what signs in.
    pub text: &'a [u8],
}

/// The program of a store did not run to its end. Its answers are worth nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StoreNotRun;

/// Why a store did not do what it was asked.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the store does not answer")]
    Network,
    #[error("the player has to sign in")]
    SignedOut,
    #[error("the store refuses it")]
    Refused,
    #[error("the store lacks what it should have")]
    Missing,
    #[error("the account does not own the game")]
    NotOwned,
    #[error("the game cannot be downloaded yet")]
    NotReleased,
    #[error("the game needs the program of another store")]
    OtherStore,
    #[error("another engine runs the game")]
    OtherEngine,
    #[error("the store keeps no saves of the game")]
    NoSaves,
    #[error("the store holds another save")]
    Changed,
    #[error("what came is not what the store describes")]
    Damaged,
    #[error("the storage is full")]
    NoRoom,
    #[error("the store has no such request")]
    UnknownRequest,
    #[error("the program of the store failed")]
    Failed,
    #[error("it was stopped")]
    Stopped,
}

/// How far an installation is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StoreProgress {
    pub left: StoreWork,
    /// Of that work, from 0 to 1.
    pub done: f64,
}

/// What an installation has to do, in bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StoreWork {
    pub download: u64,
    pub written: u64,
    /// What the game takes in the end.
    pub installed: u64,
}

/// Where an installation writes.
#[derive(Clone, Copy)]
pub struct StoreDestination<'a> {
    /// A directory of this installation alone, which stays from one run to the next. The
    /// program can put anything there.
    pub directory: &'a Path,
    /// The files of the version that it updates, on the same file system, which stay as they
    /// are.
    pub updated: Option<&'a Path>,
    pub place: Place,
    /// Whether that place has room for so many more bytes.
    pub has_room: &'a dyn Fn(u64) -> bool,
}

/// A store that is installed. At most one installation of a game and one other request run at
/// a time: more of them wait for their turn. Every call blocks until the store answered: call
/// it off the UI thread.
pub struct Store {
    runner: Arc<dyn StoreRunner>,
    content: PathBuf,
    content_dir: PathBuf,
    /// Holds the state of the store, and the directory of the requests that need none.
    directory: PathBuf,
    installing: Mutex<()>,
    short: Mutex<()>,
    /// Held while a save of the console is compared with that of the store, and while the
    /// account changes.
    saving: Mutex<()>,
    /// How many wait to change the account, for which the saves stop.
    changing: AtomicUsize,
    /// Whether the storage of a directory has no space left but its reserve.
    is_full: fn(Place, &Path) -> bool,
    /// How long a request may last.
    patience: fn(&Request) -> Option<Duration>,
}

impl Store {
    /// The store whose recipe is `content` in `content_dir`, the directory of what is
    /// installed. It keeps what it knows in `directory`.
    pub fn new(
        runner: Arc<dyn StoreRunner>,
        content: &Path,
        content_dir: &Path,
        directory: &Path,
    ) -> io::Result<Self> {
        let store = Self {
            runner,
            content: content.to_owned(),
            content_dir: content_dir.to_owned(),
            directory: directory.to_owned(),
            installing: Mutex::new(()),
            short: Mutex::new(()),
            saving: Mutex::new(()),
            changing: AtomicUsize::new(0),
            is_full: limits::is_full,
            patience: Request::patience,
        };
        fs::create_dir_all(store.state_dir())?;
        Ok(store)
    }

    fn state_dir(&self) -> PathBuf {
        self.directory.join(STATE_DIR)
    }

    /// Waits until no save goes from an account to the console or back, and keeps the account
    /// from changing for as long as what it returns is there. What moves saves stops at once.
    fn account_turn(&self, pace: &dyn Fn() -> Pace) -> Result<MutexGuard<'_, ()>, StoreError> {
        self.changing.fetch_add(1, Ordering::Relaxed);
        let turn = turn(&self.saving, pace);
        self.changing.fetch_sub(1, Ordering::Relaxed);
        turn
    }

    /// Whether what moves a save goes on.
    fn save_pace(&self, pace: &dyn Fn() -> Pace) -> Pace {
        if self.changing.load(Ordering::Relaxed) > 0 {
            Pace::Stop
        } else {
            pace()
        }
    }

    /// Signs in with what the page of the store gave.
    pub fn sign_in(
        &self,
        code: &str,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<StoreAccount, StoreError> {
        let _turn = turn(&self.short, pace)?;
        let request = Request::new("sign-in", language, json!({ "code": code }));
        self.ask_alone(&request, pace)?.account()
    }

    pub fn sign_out(&self, language: &str, pace: &dyn Fn() -> Pace) -> Result<(), StoreError> {
        let _turn = turn(&self.short, pace)?;
        self.ask_alone(&Request::new("sign-out", language, json!({})), pace)?;
        Ok(())
    }

    /// The games of the account. Those of `installed` have a version, if the store has one.
    pub fn games(
        &self,
        installed: &[&str],
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<Vec<StoreGame>, StoreError> {
        let request = Request::new("list", language, json!({ "installed": installed }));
        Ok(self
            .ask_short(&request, || self.empty_dir(), pace)?
            .games()?)
    }

    /// Brings the game to its current version, from what an earlier installation left in the
    /// directory of `destination`. Returns what the store says of it, and the directory of its
    /// files.
    pub fn install(
        &self,
        game: &str,
        destination: StoreDestination<'_>,
        language: &str,
        progress: &mut dyn FnMut(StoreProgress),
        pace: &dyn Fn() -> Pace,
    ) -> Result<(StoreInstall, PathBuf), StoreError> {
        let request_dir = destination.directory;
        let _turn = turn(&self.installing, pace)?;
        let request = Request::new(
            "install",
            language,
            json!({
                "game": game,
                "directory": format!("{REQUEST}/{GAME}"),
                "record": format!("{REQUEST}/{RECORD}"),
            }),
        );
        // A session can end several times during a long download, as long as less is left to
        // download than the time before.
        let mut before = u64::MAX;
        let mut fruitless = 0;
        loop {
            // The program writes beside it too, and may have put anything there.
            tree::create(request_dir, GAME).map_err(refused_tree)?;
            for left in [WORK, UPDATED] {
                remove_if_there(&request_dir.join(left))?;
            }
            let watch = Watch::new(destination, pace)?;
            let outcome = self.run(
                &request,
                destination.place,
                request_dir,
                destination.updated,
                &mut |line| {
                    if let Some(told) = watch.hear(line) {
                        progress(told);
                    }
                },
                &|| watch.pace(),
            );
            watch.check_end()?;
            match outcome {
                Err(Refusal::Expired) => {
                    let left = watch.left.get().map_or(before, |left| left.download);
                    fruitless = if left < before { 0 } else { fruitless + 1 };
                    before = left;
                    if fruitless == FRUITLESS_LIMIT {
                        return Err(StoreError::SignedOut);
                    }
                    self.renew(language, pace)?;
                }
                outcome => {
                    let answers = outcome?;
                    let written = tree::create(request_dir, GAME).map_err(refused_tree)?;
                    let game_dir = match destination.updated {
                        Some(older) => {
                            let updated = request_dir.join(UPDATED);
                            overlay::stack(older, &written, &updated)?;
                            overlay::clear(&updated)?;
                            updated
                        }
                        None => written,
                    };
                    return Ok((answers.install(&game_dir)?, game_dir));
                }
            }
        }
    }

    /// What starts a game with the network, by the token of its installation, and the file that
    /// proves its ownership, for a game that asks for one. That file is there until the next
    /// call.
    pub fn token(
        &self,
        token: &StoreToken,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<(Vec<ArgumentTemplate>, Option<PathBuf>), StoreError> {
        let parameters = json!({
            "token": token.as_value(),
            "proof": format!("{REQUEST}/{PROOF}"),
        });
        let request = Request::new("token", language, parameters);
        let request_dir = self.directory.join("start");
        let proof = request_dir.join(PROOF);
        let directory = || emptied(&request_dir);
        let answers = self.ask_short(&request, directory, pace)?;
        let arguments = answers.token_arguments()?;
        let has_proof = match fs::symlink_metadata(&proof) {
            Ok(proof) if proof.is_file() && proof.len() <= PROOF_LIMIT => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            _ => {
                warn!("the proof of a store is not a file, or is too large");
                return Err(StoreError::Failed);
            }
        };
        if !has_proof && arguments.iter().any(ArgumentTemplate::names_proof) {
            warn!("a store names a proof that it did not write");
            return Err(StoreError::Failed);
        }
        Ok((arguments, has_proof.then_some(proof)))
    }

    /// The save that the store holds, if there is one.
    pub fn save_state(
        &self,
        game: &str,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<Option<StoreSave>, StoreError> {
        let request = Request::new("save-state", language, json!({ "game": game }));
        Ok(self
            .ask_short(&request, || self.empty_dir(), pace)?
            .save_state()?)
    }

    /// Writes the save that the store holds, which is `save`, in the directory `request_dir`,
    /// emptied first: a folder for each of those that the installation gave.
    pub fn fetch_save(
        &self,
        game: &str,
        save: &str,
        request_dir: &Path,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<(), StoreError> {
        let parameters = json!({ "game": game, "save": save, "directory": REQUEST });
        let request = Request::new("fetch-save", language, parameters);
        let fetched = self
            .ask_short(&request, || emptied(request_dir), pace)?
            .save()?;
        if fetched.as_deref() != Some(save) {
            return Err(StoreError::Changed);
        }
        tree::settle(request_dir).map_err(refused_tree)?;
        Ok(())
    }

    /// Sends the save in `request_dir`, laid out as [`fetch_save`](Self::fetch_save) does, and
    /// gives the name of what the store then holds.
    pub fn send_save(
        &self,
        game: &str,
        request_dir: &Path,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<Option<String>, StoreError> {
        let parameters = json!({ "game": game, "directory": REQUEST });
        let request = Request::new("send-save", language, parameters);
        Ok(self
            .ask_short(&request, || Ok(request_dir.to_owned()), pace)?
            .save()?)
    }

    fn renew(&self, language: &str, pace: &dyn Fn() -> Pace) -> Result<(), StoreError> {
        let _turn = turn(&self.short, pace)?;
        self.ask_alone(&Request::new("renew", language, json!({})), pace)?;
        Ok(())
    }

    /// Asks a request that is no installation, once more with a new session when the old one
    /// has ended. `directory` makes that of the request ready, for each time.
    fn ask_short(
        &self,
        request: &Request,
        directory: impl Fn() -> io::Result<PathBuf>,
        pace: &dyn Fn() -> Pace,
    ) -> Result<Answers, StoreError> {
        let _turn = turn(&self.short, pace)?;
        let ask = || {
            self.run(
                request,
                Place::Console,
                &directory()?,
                None,
                &mut |_| {},
                pace,
            )
        };
        match ask() {
            Err(Refusal::Expired) => {
                self.ask_alone(&Request::new("renew", &request.language, json!({})), pace)?;
                Ok(ask()?)
            }
            outcome => Ok(outcome?),
        }
    }

    /// Asks a request about the session itself.
    fn ask_alone(&self, request: &Request, pace: &dyn Fn() -> Pace) -> Result<Answers, StoreError> {
        let directory = self.empty_dir()?;
        Ok(self.run(request, Place::Console, &directory, None, &mut |_| {}, pace)?)
    }

    /// The directory of a request that needs none.
    fn empty_dir(&self) -> io::Result<PathBuf> {
        emptied(&self.directory.join("request"))
    }

    /// Waits until no request runs, and keeps others from starting for as long as what it
    /// returns is there.
    pub(crate) fn idle(
        &self,
        pace: &dyn Fn() -> Pace,
    ) -> Result<(MutexGuard<'_, ()>, MutexGuard<'_, ()>), StoreError> {
        Ok((turn(&self.installing, pace)?, turn(&self.short, pace)?))
    }

    /// Runs the program for one request, whose directory is at `place`. `told` gets every line
    /// but the last.
    fn run(
        &self,
        request: &Request,
        place: Place,
        request_dir: &Path,
        updated: Option<&Path>,
        told: &mut dyn FnMut(&answers::Line),
        pace: &dyn Fn() -> Pace,
    ) -> Result<Answers, Refusal> {
        let text = serde_json::to_vec(request).map_err(io::Error::from)?;
        // On a storage that is full already, what needs next to no room still goes.
        let had_room = !(self.is_full)(place, request_dir);
        if !had_room && request.brings_files() {
            return Err(Refusal::Store(StoreError::NoRoom));
        }
        let patience = (self.patience)(request);
        let started = Instant::now();
        let stopped = Cell::new(None);
        let state_dir = self.state_dir();
        let question = StoreQuestion {
            content: &self.content,
            content_dir: &self.content_dir,
            state_dir: &state_dir,
            request_dir,
            updated,
            text: &text,
        };
        let mut answers = Answers::default();
        let ran = self.runner.ask(
            question,
            &mut |line| {
                if let Some(line) = answers.read(line) {
                    told(line);
                }
            },
            &|| {
                let pace = pace();
                let end = if pace == Pace::Stop {
                    StoreError::Stopped
                } else if had_room && (self.is_full)(place, request_dir) {
                    StoreError::NoRoom
                } else if patience.is_some_and(|patience| started.elapsed() >= patience) {
                    StoreError::Network
                } else {
                    return pace;
                };
                stopped.set(stopped.get().or(Some(end)));
                Pace::Stop
            },
        );
        // It may have answered just before.
        if ran.is_err() {
            return Err(Refusal::Store(stopped.get().unwrap_or_else(|| {
                warn!(
                    request = request.request,
                    "the program of a store did not run"
                );
                StoreError::Failed
            })));
        }
        let ended = answers.ended();
        if let Err(refusal) = &ended {
            info!(
                request = request.request,
                ?refusal,
                "a store did not do what it was asked"
            );
        }
        ended
    }
}

/// Waits for the turn of a request, unless it is stopped before.
fn turn<'m>(
    turns: &'m Mutex<()>,
    pace: &dyn Fn() -> Pace,
) -> Result<MutexGuard<'m, ()>, StoreError> {
    loop {
        match turns.try_lock() {
            Ok(turn) => return Ok(turn),
            Err(TryLockError::Poisoned(turn)) => return Ok(turn.into_inner()),
            Err(TryLockError::WouldBlock) if pace() == Pace::Stop => {
                return Err(StoreError::Stopped);
            }
            Err(TryLockError::WouldBlock) => thread::sleep(TURN_INTERVAL),
        }
    }
}

/// The directory at `path`, new.
fn emptied(path: &Path) -> io::Result<PathBuf> {
    remove_if_there(path)?;
    fs::create_dir(path)?;
    Ok(path.to_owned())
}

/// Deletes what the program of the store in `directory` keeps, its session with it.
fn forget_session(directory: &Path) -> io::Result<()> {
    emptied(&directory.join(STATE_DIR)).map(|_| ())
}

fn remove_if_there(directory: &Path) -> io::Result<()> {
    match remove_tree(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// What a program wrote is not what it may write.
fn refused_tree(refusal: tree::Refusal) -> StoreError {
    match refusal {
        tree::Refusal::Io { error, .. } => error.into(),
        refusal => {
            warn!(%refusal, "refusing what the program of a store wrote");
            StoreError::Failed
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        warn!(%error, "a request to a store could not be prepared");
        if matches!(
            error.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
        ) {
            Self::NoRoom
        } else {
            Self::Failed
        }
    }
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        warn!(%error, "the library cannot be read for a store");
        Self::Failed
    }
}

/// What the program reads.
#[derive(Serialize)]
struct Request {
    request: &'static str,
    language: String,
    #[serde(flatten)]
    parameters: Value,
}

impl Request {
    fn new(request: &'static str, language: &str, parameters: Value) -> Self {
        Self {
            request,
            language: language.to_owned(),
            parameters,
        }
    }

    /// How long it may last; `None` for one that tells how far it is.
    fn patience(&self) -> Option<Duration> {
        match self.request {
            "install" => None,
            "fetch-save" | "send-save" => Some(SAVE_PATIENCE),
            _ => Some(PATIENCE),
        }
    }

    /// Whether it writes files of the store's for the console to keep.
    fn brings_files(&self) -> bool {
        matches!(self.request, "install" | "fetch-save")
    }
}

/// Watches what an installation writes.
struct Watch<'a> {
    destination: StoreDestination<'a>,
    asked: &'a dyn Fn() -> Pace,
    /// Bytes that the directory held at first.
    before: u64,
    left: Cell<Option<StoreWork>>,
    measured: Cell<Instant>,
    /// Why the program was ended.
    fault: RefCell<Option<StoreError>>,
}

impl<'a> Watch<'a> {
    fn new(destination: StoreDestination<'a>, asked: &'a dyn Fn() -> Pace) -> io::Result<Self> {
        Ok(Self {
            destination,
            asked,
            before: tree::measure(destination.directory, Unreadable::LeaveOut)?.bytes,
            left: Cell::new(None),
            measured: Cell::new(Instant::now()),
            fault: RefCell::new(None),
        })
    }

    /// What a line says of how far the program is.
    fn hear(&self, line: &answers::Line) -> Option<StoreProgress> {
        match line {
            answers::Line::Left(left) => {
                if self.left.get().is_some() {
                    self.end(StoreError::Failed, "it said twice what is left to do");
                    return None;
                }
                if !(self.destination.has_room)(left.written) {
                    self.end(StoreError::NoRoom, "there is not enough space");
                    return None;
                }
                self.left.set(Some(*left));
                Some(StoreProgress {
                    left: *left,
                    done: 0.0,
                })
            }
            answers::Line::Progress(done) => {
                let left = self.left.get()?;
                Some(StoreProgress { left, done: *done })
            }
        }
    }

    fn end(&self, error: StoreError, why: &str) {
        warn!(%error, why, "ending an installation from a store");
        self.fault.borrow_mut().get_or_insert(error);
    }

    fn pace(&self) -> Pace {
        let asked = (self.asked)();
        if asked != Pace::Run {
            return asked;
        }
        if self.measured.get().elapsed() >= MEASURE_INTERVAL {
            self.measure();
            self.measured.set(Instant::now());
        }
        if self.fault.borrow().is_some() {
            return Pace::Stop;
        }
        Pace::Run
    }

    /// Whether the program wrote no more than it said.
    fn measure(&self) {
        let allowed = self
            .before
            .saturating_add(self.left.get().map_or(0, |left| left.written))
            .saturating_add(NOTES_LIMIT);
        match tree::measure(self.destination.directory, Unreadable::LeaveOut) {
            Ok(contents) if contents.bytes <= allowed => {}
            Ok(_) => self.end(StoreError::Failed, "it writes more than it said"),
            Err(_) => self.end(StoreError::Failed, "what it writes cannot be read"),
        }
    }

    /// Why the program was ended, or should have been.
    fn check_end(&self) -> Result<(), StoreError> {
        self.measure();
        (*self.fault.borrow()).map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A program that gives the lines of its answer after `work` in the directory of the
    /// request.
    struct Program<F>(F, &'static str);

    impl<F: Fn(&Path) + Send + Sync> StoreRunner for Program<F> {
        fn ask(
            &self,
            question: StoreQuestion<'_>,
            answered: &mut dyn FnMut(&[u8]),
            pace: &dyn Fn() -> Pace,
        ) -> Result<(), StoreNotRun> {
            let Self(work, answer) = self;
            work(question.request_dir);
            if pace() == Pace::Stop {
                return Err(StoreNotRun);
            }
            answered(answer.as_bytes());
            Ok(())
        }
    }

    /// A store on a storage that is full once it holds a file `full` beside the request.
    fn store(runner: impl StoreRunner + 'static, root: &Path) -> io::Result<Store> {
        let mut store = Store::new(Arc::new(runner), root, root, root)?;
        store.is_full = |_, directory| directory.with_file_name("full").exists();
        Ok(store)
    }

    #[test]
    fn a_store_that_hangs_does_not_keep_the_next_request_waiting() -> TestResult {
        /// A program that says nothing until it is stopped, but for the request `sign-out`.
        struct Hangs;

        impl StoreRunner for Hangs {
            fn ask(
                &self,
                question: StoreQuestion<'_>,
                answered: &mut dyn FnMut(&[u8]),
                pace: &dyn Fn() -> Pace,
            ) -> Result<(), StoreNotRun> {
                if String::from_utf8_lossy(question.text).contains("sign-out") {
                    answered(br#"{"done": {}}"#);
                    return Ok(());
                }
                while pace() == Pace::Run {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(StoreNotRun)
            }
        }

        let root = tempfile::tempdir()?;
        let mut store = store(Hangs, root.path())?;
        store.patience = |request| request.patience().map(|_| Duration::from_millis(20));
        let run = || Pace::Run;
        assert_eq!(store.games(&[], "en", &run), Err(StoreError::Network));
        assert_eq!(store.sign_out("en", &run), Ok(()));
        Ok(())
    }

    #[test]
    fn a_request_does_not_fill_the_storage() -> TestResult {
        const RUN: &dyn Fn() -> Pace = &|| Pace::Run;
        let root = tempfile::tempdir()?;
        let request = root.path().join("save");
        let fills = Program(
            |request: &Path| drop(fs::write(request.with_file_name("full"), "")),
            r#"{"done": {"games": [], "save": "a", "version": "1"}}"#,
        );
        let store = store(fills, root.path())?;
        assert_eq!(store.games(&[], "en", RUN), Err(StoreError::NoRoom));
        // It was full before: only what brings nothing goes.
        assert_eq!(store.games(&[], "en", RUN)?, []);
        let fetched = store.fetch_save("quest", "a", &request, "en", RUN);
        assert_eq!(fetched, Err(StoreError::NoRoom));
        let destination = StoreDestination {
            directory: &request,
            updated: None,
            place: Place::Console,
            has_room: &|_| true,
        };
        let installed = store.install("quest", destination, "en", &mut |_| {}, RUN);
        assert_eq!(installed.err(), Some(StoreError::NoRoom));

        fs::remove_file(root.path().join("full"))?;
        let fetched = store.fetch_save("quest", "a", &request, "en", RUN);
        assert_eq!(fetched, Err(StoreError::NoRoom));
        Ok(())
    }
}
