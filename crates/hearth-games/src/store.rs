//! One request to the program of a store, in a unit of its own (`protocols/store.md`).

use std::fs::File;
use std::io::{self, ErrorKind, PipeReader, Read as _, Seek as _, Write as _};
use std::path::Path;
use std::pin::pin;
use std::task::Poll;

use async_io::Async;
use futures_util::future::{self, Either};
use futures_util::{Stream, StreamExt as _};
use rustix::fs::{MemfdFlags, memfd_create};

use crate::games::{AbandonedUnit, Error, Games, Result, absolute_utf8};
use crate::unit::{InstallationPlan, StoreDirectories, UnitName};
use crate::{Engine, Exit};

/// Largest line of an answer, in bytes.
const LINE_LIMIT: usize = 16 * 1024 * 1024;

const READ_SIZE: usize = 64 * 1024;

/// What a store is asked. All paths are absolute.
#[derive(Clone, Copy, Debug)]
pub struct StoreRequest<'a> {
    pub engine: &'a Engine,
    /// The recipe of the store, in `content_dir`.
    pub content: &'a Path,
    /// The directory of what is installed.
    pub content_dir: &'a Path,
    /// The directory of what the store keeps, which it writes in.
    pub state_dir: &'a Path,
    /// The directory of the request, which it writes in.
    pub request_dir: &'a Path,
    /// The files of the game that the request updates. The program finds them in `game`, in the
    /// directory of the request, which holds only what it changes there, as the upper layer of
    /// an overlay. They stay as they are.
    pub updated: Option<&'a Path>,
    /// What the program reads.
    pub text: &'a [u8],
}

/// What becomes of a program that runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pace {
    Run,
    /// It stays where it is, and is told nothing.
    Freeze,
    /// It is killed.
    Stop,
}

impl Games {
    /// Has the program of a store answer a request, to its end, and calls `answered` with each
    /// line. It runs until `pace` says otherwise; [`Pace::Stop`] fails with
    /// [`Error::Cancelled`]. If the future is dropped, the unit is killed in the background.
    pub async fn ask_store(
        &self,
        request: StoreRequest<'_>,
        mut answered: impl FnMut(&[u8]),
        pace: impl Stream<Item = Pace>,
    ) -> Result<()> {
        let StoreRequest {
            engine,
            content,
            content_dir,
            state_dir,
            request_dir,
            updated,
            text,
        } = request;
        let content_dir = absolute_utf8(content_dir)?;
        let directories = StoreDirectories {
            state: absolute_utf8(state_dir)?,
            request: absolute_utf8(request_dir)?,
            updated: updated.map(absolute_utf8).transpose()?,
        };
        let (program, command) = engine
            .answer_command(absolute_utf8(content)?, content_dir, directories)
            .ok_or_else(|| Error::RunsNoStore(engine.id().to_owned()))?;
        let unit = UnitName::generate_installation();
        let (output, answers) = io::pipe()?;
        let properties = InstallationPlan::for_store(
            &unit,
            program,
            command,
            content_dir,
            directories,
            (memory_file(text)?.into(), answers.into()),
            self.paths(),
        )
        .properties();
        let mut lines = Lines::new(output)?;

        let mut abandoned = AbandonedUnit::new(self, &unit);
        let run = async {
            let handle = self.start_unit(&unit, &properties, None).await?;
            // They hold the end of the pipe that the program writes to.
            drop(properties);
            let mut ended = pin!(handle.ended());
            let mut pace = pin!(pace.chain(futures_util::stream::pending()));
            let mut is_open = true;
            let mut is_frozen = false;
            loop {
                let heard = pin!(if is_open {
                    Either::Left(lines.next())
                } else {
                    Either::Right(future::pending())
                });
                // The first that is ready goes first: a program that never stops speaking
                // keeps neither its end nor its pace from being seen.
                let news = future::select(pace.next(), heard);
                match future::select(ended.as_mut(), news).await {
                    Either::Left((exit, _)) => return exit,
                    Either::Right((Either::Left((Some(Pace::Stop), _)), _)) => {
                        return Err(Error::Cancelled);
                    }
                    Either::Right((Either::Left((pace, _)), _)) => {
                        let freezes = pace == Some(Pace::Freeze);
                        if freezes != is_frozen {
                            let done = if freezes {
                                handle.freeze().await
                            } else {
                                handle.thaw().await
                            };
                            match done {
                                Err(Error::Ended(exit)) => return Ok(exit),
                                done => done?,
                            }
                            is_frozen = freezes;
                        }
                    }
                    Either::Right((Either::Right((line, _)), _)) => match line? {
                        Some(line) => answered(&line),
                        None => is_open = false,
                    },
                }
            }
        };
        let outcome = run.await;
        if outcome.is_err() {
            self.end_unit(&unit).await;
        }
        abandoned.unit = None;
        let exit = outcome?;
        while let Some(line) = lines.left()? {
            answered(&line);
        }
        match exit {
            Exit::Normal => Ok(()),
            exit => Err(Error::InstallationFailed(exit)),
        }
    }
}

/// A file in memory alone that holds `text`, to be read from its start.
pub(crate) fn memory_file(text: &[u8]) -> io::Result<File> {
    let mut file = File::from(memfd_create("hearth-request", MemfdFlags::CLOEXEC)?);
    file.write_all(text)?;
    file.rewind()?;
    Ok(file)
}

/// Lets the other tasks of the executor run.
async fn yield_now() {
    let mut has_yielded = false;
    future::poll_fn(|context| {
        if has_yielded {
            return Poll::Ready(());
        }
        has_yielded = true;
        context.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

/// The lines that come through a pipe, without their ends.
struct Lines {
    pipe: Async<PipeReader>,
    /// What was read and not given yet.
    read: Vec<u8>,
    /// How much of it is known to hold no end of a line.
    searched: usize,
    is_over: bool,
}

impl Lines {
    fn new(pipe: PipeReader) -> io::Result<Self> {
        Ok(Self {
            pipe: Async::new(pipe)?,
            read: Vec::new(),
            searched: 0,
            is_over: false,
        })
    }

    /// The next line; `None` once every end of the pipe that writes is closed. What a future
    /// that is dropped has read is not lost.
    async fn next(&mut self) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(line) = self.take()? {
                return Ok(Some(line));
            }
            if self.is_over {
                return Ok(None);
            }
            if self.fill()? {
                yield_now().await;
            } else {
                self.pipe.readable().await?;
            }
        }
    }

    /// The next line of what is in the pipe already.
    fn left(&mut self) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(line) = self.take()? {
                return Ok(Some(line));
            }
            if self.is_over || !self.fill()? {
                return Ok(None);
            }
        }
    }

    /// Reads what the pipe has, and says whether it had something or is over.
    fn fill(&mut self) -> io::Result<bool> {
        let mut some = [0; READ_SIZE];
        match self.pipe.get_ref().read(&mut some) {
            Ok(length) => {
                self.is_over = length == 0;
                self.read.extend_from_slice(&some[..length]);
                Ok(true)
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(false),
            Err(error) if error.kind() == ErrorKind::Interrupted => Ok(true),
            Err(error) => Err(error),
        }
    }

    /// The first line that was read. The last one needs no end.
    fn take(&mut self) -> Result<Option<Vec<u8>>> {
        let end = self.read[self.searched..]
            .iter()
            .position(|&byte| byte == b'\n')
            .map(|at| self.searched + at);
        let length = end.unwrap_or(self.read.len());
        if length > LINE_LIMIT {
            return Err(Error::LongAnswer);
        }
        if let Some(end) = end {
            let rest = self.read.split_off(end + 1);
            let mut line = std::mem::replace(&mut self.read, rest);
            line.pop();
            self.searched = 0;
            return Ok(Some(line));
        }
        self.searched = length;
        if self.is_over && length > 0 {
            self.searched = 0;
            return Ok(Some(std::mem::take(&mut self.read)));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// The lines of what is written in `parts`, each on its own.
    fn read(parts: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>> {
        let (reader, mut writer) = io::pipe()?;
        let written = thread::spawn(move || {
            for part in parts {
                // Fails once the reader gave up.
                if writer.write_all(&part).is_err() {
                    break;
                }
                thread::yield_now();
            }
        });
        let mut lines = Lines::new(reader)?;
        let read = async_io::block_on(async {
            let mut read = Vec::new();
            while let Some(line) = lines.next().await? {
                read.push(line);
            }
            Ok(read)
        });
        drop(lines);
        assert!(written.join().is_ok());
        read
    }

    #[test]
    fn lines_are_read_however_they_come() -> TestResult {
        let long = vec![b'x'; 3 * READ_SIZE];
        let parts = [b"one\ntw".as_slice(), b"o\n\n", &long, b"\nlast"];
        let lines = read(parts.map(<[u8]>::to_vec).to_vec())?;
        assert_eq!(lines, [b"one".as_slice(), b"two", b"", &long, b"last"]);
        assert!(read(Vec::new())?.is_empty());
        Ok(())
    }

    #[test]
    fn a_line_has_a_limit() -> TestResult {
        let whole = vec![b'x'; LINE_LIMIT];
        assert_eq!(read(vec![whole.clone(), b"\n".to_vec()])?.len(), 1);
        let over = read(vec![whole, b"x".to_vec()]);
        assert!(matches!(over, Err(Error::LongAnswer)));
        Ok(())
    }

    #[test]
    fn what_a_program_that_ended_left_is_read_without_waiting() -> TestResult {
        let (reader, mut writer) = io::pipe()?;
        let mut lines = Lines::new(reader)?;
        writer.write_all(b"one\ntwo\n")?;
        assert_eq!(lines.left()?, Some(b"one".to_vec()));
        assert_eq!(lines.left()?, Some(b"two".to_vec()));
        assert_eq!(lines.left()?, None);
        Ok(())
    }

    #[test]
    fn a_request_is_read_from_its_start() -> TestResult {
        let mut text = String::new();
        memory_file(b"{}")?.read_to_string(&mut text)?;
        assert_eq!(text, "{}");
        Ok(())
    }
}
