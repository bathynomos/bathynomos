//! Reading books in a process that can do nothing else.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use bathynomos_confined::{Ended, Reader, confine, standard_input};

use crate::about::{About, Error, read_telling};
use crate::cover;
use crate::sheet::read_sheet;

/// What a process reads to tell of a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Book,
    /// What is written beside a book about it.
    Sheet,
}

/// What a process is started for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Tell(Task),
    /// Makes the cover of a book small.
    Cover,
}

impl Work {
    const ALL: [Self; 3] = [Self::Tell(Task::Book), Self::Tell(Task::Sheet), Self::Cover];

    /// The argument that a program which calls [`read_confined`] is started with.
    fn argument(self) -> &'static str {
        match self {
            Self::Tell(Task::Book) => "read-book",
            Self::Tell(Task::Sheet) => "read-sheet",
            Self::Cover => "read-cover",
        }
    }

    /// What a program was started for with this argument, if it was for that.
    pub fn asked(argument: &OsStr) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|work| argument == work.argument())
    }

    /// The most processor time it takes, in seconds. What tells about a book may only be reached
    /// by unpacking all of it, while someone waits for a cover.
    fn seconds(self) -> u64 {
        match self {
            Self::Tell(_) => 60,
            Self::Cover => 15,
        }
    }

    /// How long it may take in all, for a slow disk.
    fn deadline(self) -> Duration {
        match self {
            Self::Tell(_) => Duration::from_secs(5 * 60),
            Self::Cover => Duration::from_secs(20),
        }
    }
}

/// The most memory it takes, in bytes. Unpacking a RAR takes half of it at most.
const MEMORY: u64 = 256 << 20;

/// The most it writes, in bytes.
const ANSWER: u64 = 1 << 20;

/// What it exits with. Any other end but a success is that of a damaged file.
const NOT_A_BOOK: u8 = 3;
const CLOSED: u8 = 4;
const UNREADABLE: u8 = 5;
const NOT_CONFINED: u8 = 6;

/// Why there is nothing to tell of a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unread {
    #[error("it is not a book")]
    NotABook,
    #[error("it is protected, or compressed in a way that is not read")]
    Closed,
    #[error("it is damaged")]
    Damaged,
    /// The file may be read another time.
    #[error("the file cannot be read")]
    Unreadable,
    /// No book can be read on this system.
    #[error("the system does not let a program give up its rights (seccomp)")]
    NotConfined,
}

/// The program that reads books: one that calls [`read_confined`] when it is started for a
/// [`Work`].
#[derive(Debug, Clone, Copy)]
pub struct BookReader<'a> {
    pub program: &'a Path,
}

impl BookReader<'_> {
    /// What `file` tells about a book. `is_stopped` is that of [`Reader::read`]; a
    /// book that nobody waits for any more is [`Unread::Unreadable`]. The outer error is that
    /// of a program that cannot run.
    pub fn about(
        self,
        task: Task,
        file: File,
        is_stopped: impl FnMut(Duration) -> bool,
    ) -> io::Result<Result<About, Unread>> {
        Ok(understand(&self.run(Work::Tell(task), file, is_stopped)?))
    }

    /// A small JPEG of the cover of the book in `file`, `None` when it has none that is read. The
    /// rest is as in [`BookReader::about`].
    pub fn cover(
        self,
        file: File,
        is_stopped: impl FnMut(Duration) -> bool,
    ) -> io::Result<Result<Option<Vec<u8>>, Unread>> {
        let ended = self.run(Work::Cover, file, is_stopped)?;
        Ok(if ended.status.success() {
            Ok(Some(ended.written).filter(|cover| !cover.is_empty()))
        } else {
            Err(refusal(&ended).unwrap_or_else(|| blame(&ended)))
        })
    }

    fn run(
        self,
        work: Work,
        file: File,
        is_stopped: impl FnMut(Duration) -> bool,
    ) -> io::Result<Ended> {
        let reader = Reader {
            program: self.program,
            task: work.argument(),
            most: ANSWER,
            deadline: work.deadline(),
        };
        reader.read(file, is_stopped)
    }
}

/// Why nothing that a process wrote counts, if so.
fn refusal(ended: &Ended) -> Option<Unread> {
    match ended.status.code().map(u8::try_from) {
        Some(Ok(NOT_A_BOOK)) => Some(Unread::NotABook),
        Some(Ok(CLOSED)) => Some(Unread::Closed),
        Some(Ok(UNREADABLE)) => Some(Unread::Unreadable),
        Some(Ok(NOT_CONFINED)) => Some(Unread::NotConfined),
        _ if ended.was_killed() => Some(Unread::Unreadable),
        _ => None,
    }
}

/// Why a process that ended in another way wrote nothing that can be used.
fn blame(ended: &Ended) -> Unread {
    if ended.is_late {
        Unread::Unreadable
    } else {
        Unread::Damaged
    }
}

/// What a process tells by what it wrote and how it ended.
fn understand(ended: &Ended) -> Result<About, Unread> {
    if let Some(why) = refusal(ended) {
        return Err(why);
    }
    // Each line says more than the one before, and the last may be cut.
    let lines = ended.written.split_inclusive(|byte| *byte == b'\n').rev();
    let told = lines.filter(|line| line.ends_with(b"\n"));
    let about = told.map(serde_json::from_slice).find_map(Result::ok);
    about.ok_or_else(|| blame(ended))
}

/// Writes what the file that is the standard input tells about a book, a line of JSON. One
/// that takes long to unpack gets a line that names its kind first, which is left if the rest
/// is too much for the limits of the process. For [`Work::Cover`], writes the JPEG, or nothing.
/// It confines the process, so the program calls it before anything else.
pub fn read_confined(work: Work) -> ExitCode {
    if confine(MEMORY, work.seconds()).is_err() {
        return NOT_CONFINED.into();
    }
    match answer(work) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::NotABook) => NOT_A_BOOK.into(),
        Err(Error::Closed(_)) => CLOSED.into(),
        Err(Error::File(_)) => UNREADABLE.into(),
        Err(Error::Damaged(_)) => ExitCode::FAILURE,
    }
}

fn answer(work: Work) -> Result<(), Error> {
    let file = standard_input().map_err(Error::File)?;
    match work {
        Work::Tell(Task::Book) => write(&read_telling(file, &mut write)?),
        Work::Tell(Task::Sheet) => write(&read_sheet(file)?),
        Work::Cover => {
            let cover = cover::read(file)?.unwrap_or_default();
            io::stdout().write_all(&cover).map_err(Error::File)
        }
    }
}

fn write(about: &About) -> Result<(), Error> {
    let mut line = serde_json::to_vec(about).map_err(|error| Error::File(error.into()))?;
    line.push(b'\n');
    io::stdout().write_all(&line).map_err(Error::File)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::process::ExitStatusExt as _;
    use std::process::ExitStatus;

    use super::*;

    const KILLED: i32 = 9;
    const OUT_OF_TIME: i32 = 24;

    fn exited(code: u8) -> i32 {
        i32::from(code) << 8
    }

    #[test]
    fn what_was_told_first_is_left_when_the_rest_is_too_much() -> serde_json::Result<()> {
        let about = About::nothing(crate::Kind::Pictures);
        let line = serde_json::to_string(&about)?;
        let whole = format!("{line}\n");
        let end = |written: &str, status, is_late| {
            understand(&Ended {
                status: ExitStatus::from_raw(status),
                written: written.as_bytes().to_vec(),
                is_late,
            })
        };
        for (status, is_late) in [(0, false), (OUT_OF_TIME, false), (KILLED, true)] {
            assert_eq!(end(&whole, status, is_late), Ok(about.clone()));
            assert_eq!(
                end(&format!("{whole}{{\"ki"), status, is_late),
                Ok(about.clone())
            );
        }
        assert_eq!(end(&line, exited(1), false), Err(Unread::Damaged));
        // None of these is the fault of the book.
        assert_eq!(end("", KILLED, true), Err(Unread::Unreadable));
        for status in [KILLED, exited(UNREADABLE)] {
            assert_eq!(end(&whole, status, false), Err(Unread::Unreadable));
        }
        Ok(())
    }
}
