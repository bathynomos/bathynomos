//! The files that the program is given to write.
//!
//! The store checks a file once it is whole, and the program must not change it afterwards.
//! So it is checked only when nobody can write it any more, and is not given again. An item is
//! offered, written to, checked or put in place, one at a time: what one of these finds holds
//! until the next.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::os::fd::AsFd as _;
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_peer::{Item, Reception, StoreError, StoreResult};
use bathynomos_save::Digest;

use crate::lease::{has_writers, reader};
use crate::link::lock;

/// Files that the program may write at once.
const AT_ONCE: usize = 64;

/// How long the program takes at most to close a file that it says is whole.
const CLOSING: Duration = Duration::from_secs(2);
const LOOK_AGAIN: Duration = Duration::from_millis(20);

#[derive(Default)]
pub(super) struct Sinks {
    state: Mutex<State>,
    /// Told when an item is free again.
    freed: Condvar,
}

#[derive(Default)]
struct State {
    open: Vec<Sink>,
    /// The files that were found whole.
    whole: HashMap<Item, HashSet<Digest>>,
    /// The items of which something is under way.
    busy: HashSet<Item>,
}

struct Sink {
    item: Item,
    digest: Digest,
    /// The same file, open for reading alone.
    file: File,
}

/// An item that nothing else touches, until this is dropped.
struct Turn<'a> {
    sinks: &'a Sinks,
    item: &'a Item,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        lock(&self.sinks.state).busy.remove(self.item);
        self.sinks.freed.notify_all();
    }
}

impl Sinks {
    /// Waits until nothing is under way with `item`.
    fn turn<'a>(&'a self, item: &'a Item) -> Turn<'a> {
        let mut state = self
            .freed
            .wait_while(lock(&self.state), |state| state.busy.contains(item))
            .unwrap_or_else(PoisonError::into_inner);
        state.busy.insert(item.clone());
        Turn { sinks: self, item }
    }

    /// The file that `open` opens for the program to write.
    pub(super) fn give(
        &self,
        item: &Item,
        digest: &Digest,
        open: impl FnOnce() -> StoreResult<File>,
    ) -> StoreResult<File> {
        let _turn = self.turn(item);
        let mut state = lock(&self.state);
        let is_whole = state
            .whole
            .get(item)
            .is_some_and(|whole| whole.contains(digest));
        if is_whole {
            return Err(other("the file is already whole"));
        }
        if state.open.len() >= AT_ONCE {
            // Transfers that were cut leave theirs behind.
            state
                .open
                .retain(|sink| has_writers(&sink.file).unwrap_or(true));
        }
        if state.open.len() >= AT_ONCE {
            return Err(other("too many files are being written"));
        }
        let file = open()?;
        state.open.push(Sink {
            item: item.clone(),
            digest: *digest,
            file: reader(file.as_fd())?,
        });
        Ok(file)
    }

    /// Has `receive` say which files of an item the store lacks, whatever it had of them
    /// before: these may be written again.
    pub(super) fn offer(
        &self,
        item: &Item,
        receive: impl FnOnce() -> StoreResult<Reception>,
    ) -> StoreResult<Reception> {
        let _turn = self.turn(item);
        let reception = receive()?;
        if let Reception::Missing(files) = &reception
            && let Some(whole) = lock(&self.state).whole.get_mut(item)
        {
            for file in files {
                whole.remove(&file.digest);
            }
        }
        Ok(reception)
    }

    /// Has `check` look at a file that the program says is whole.
    pub(super) fn check(
        &self,
        item: &Item,
        digest: &Digest,
        check: impl FnOnce() -> StoreResult<()>,
    ) -> StoreResult<()> {
        let _turn = self.turn(item);
        self.wait_closed(|sink| sink.item == *item && sink.digest == *digest)?;
        check()?;
        let mut state = lock(&self.state);
        state.whole.entry(item.clone()).or_default().insert(*digest);
        Ok(())
    }

    /// Has `learn` keep files that the program gives by their bytes.
    pub(super) fn learn(
        &self,
        item: &Item,
        digests: &[Digest],
        learn: impl FnOnce() -> StoreResult<()>,
    ) -> StoreResult<()> {
        let _turn = self.turn(item);
        learn()?;
        let mut state = lock(&self.state);
        let whole = state.whole.entry(item.clone()).or_default();
        whole.extend(digests);
        Ok(())
    }

    /// Has `commit` put an item in place, or drop it.
    pub(super) fn finish(
        &self,
        item: &Item,
        commit: impl FnOnce() -> StoreResult<()>,
    ) -> StoreResult<()> {
        let _turn = self.turn(item);
        self.wait_closed(|sink| sink.item == *item)?;
        commit()?;
        lock(&self.state).whole.remove(item);
        Ok(())
    }

    /// Waits until the program has closed the files that `is_meant` tells.
    fn wait_closed(&self, is_meant: impl Fn(&Sink) -> bool) -> StoreResult<()> {
        let mut waited = Duration::ZERO;
        loop {
            {
                let mut state = lock(&self.state);
                let mut is_written = false;
                for sink in state.open.iter().filter(|sink| is_meant(sink)) {
                    is_written |= has_writers(&sink.file)?;
                }
                if !is_written {
                    state.open.retain(|sink| !is_meant(sink));
                    return Ok(());
                }
            }
            if waited >= CLOSING {
                return Err(other("a file is still being written"));
            }
            thread::sleep(LOOK_AGAIN);
            waited += LOOK_AGAIN;
        }
    }
}

fn other(text: &str) -> StoreError {
    StoreError::Other(text.to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicBool, Ordering};

    use bathynomos_id::GameId;
    use bathynomos_peer::{GameKey, MissingFile};

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn item() -> Result<Item, Box<dyn std::error::Error>> {
        let game: GameId = "a".repeat(64).parse()?;
        Ok(Item::Game(GameKey {
            game,
            version: Digest::of(b"version"),
        }))
    }

    fn missing(digest: Digest) -> Reception {
        Reception::Missing(vec![MissingFile {
            digest,
            size: 4,
            held: 0,
        }])
    }

    fn open() -> StoreResult<File> {
        Ok(tempfile::tempfile()?)
    }

    #[test]
    fn a_file_is_checked_and_put_in_place_only_once_nobody_writes_it() -> TestResult {
        let (sinks, item, digest) = (Sinks::default(), item()?, Digest::of(b"file"));
        let mut file = sinks.give(&item, &digest, open)?;
        file.write_all(b"file")?;
        assert!(sinks.check(&item, &digest, || Ok(())).is_err());
        assert!(sinks.finish(&item, || Ok(())).is_err());
        drop(file);
        sinks.check(&item, &digest, || Ok(()))?;
        assert!(
            sinks.give(&item, &digest, open).is_err(),
            "a file that was checked is not written again"
        );
        sinks.finish(&item, || Ok(()))?;
        sinks.give(&item, &digest, open)?;
        Ok(())
    }

    #[test]
    fn a_file_that_is_being_checked_is_offered_and_given_only_afterwards() -> TestResult {
        let (sinks, item, digest) = (Sinks::default(), item()?, Digest::of(b"file"));
        drop(sinks.give(&item, &digest, open)?);
        let is_checked = AtomicBool::new(false);
        thread::scope(|scope| {
            let mut others = Vec::new();
            sinks.check(&item, &digest, || {
                others.push(scope.spawn(|| {
                    let offered = sinks.offer(&item, || {
                        assert!(is_checked.load(Ordering::SeqCst));
                        Ok(Reception::AlreadyHere)
                    });
                    assert!(matches!(offered, Ok(Reception::AlreadyHere)));
                }));
                others.push(scope.spawn(|| {
                    assert!(sinks.give(&item, &digest, open).is_err());
                    assert!(is_checked.load(Ordering::SeqCst));
                }));
                thread::sleep(Duration::from_millis(50));
                is_checked.store(true, Ordering::SeqCst);
                Ok(())
            })?;
            for other in others {
                assert!(other.join().is_ok());
            }
            Ok(())
        })
    }

    #[test]
    fn a_file_that_is_damaged_or_gone_is_written_again() -> TestResult {
        let (sinks, item, digest) = (Sinks::default(), item()?, Digest::of(b"file"));
        drop(sinks.give(&item, &digest, open)?);
        let damaged = sinks.check(&item, &digest, || Err(StoreError::Damaged));
        assert!(matches!(damaged, Err(StoreError::Damaged)));
        drop(sinks.give(&item, &digest, open)?);
        sinks.check(&item, &digest, || Ok(()))?;
        sinks.offer(&item, || Ok(missing(digest)))?;
        sinks.give(&item, &digest, open)?;
        Ok(())
    }

    #[test]
    fn a_file_given_by_its_bytes_is_not_written_afterwards() -> TestResult {
        let (sinks, item, digest) = (Sinks::default(), item()?, Digest::of(b"file"));
        assert!(
            sinks
                .learn(&item, &[digest], || Err(StoreError::Damaged))
                .is_err()
        );
        drop(sinks.give(&item, &digest, open)?);
        sinks.learn(&item, &[digest], || Ok(()))?;
        assert!(sinks.give(&item, &digest, open).is_err());
        Ok(())
    }

    #[test]
    fn files_left_by_transfers_that_were_cut_make_room() -> TestResult {
        let (sinks, item) = (Sinks::default(), item()?);
        for number in 0..AT_ONCE {
            drop(sinks.give(&item, &Digest::of(&number.to_be_bytes()), open)?);
        }
        let held = (0..AT_ONCE)
            .map(|number| sinks.give(&item, &Digest::of(&number.to_be_bytes()), open))
            .collect::<StoreResult<Vec<_>>>()?;
        assert!(sinks.give(&item, &Digest::of(b"more"), open).is_err());
        drop(held);
        sinks.give(&item, &Digest::of(b"more"), open)?;
        Ok(())
    }
}
