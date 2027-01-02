//! What the file of a film holds, and its pictures at any moment, read by a program of its
//! own: a film comes from strangers, and one that is damaged only ends that program.

use std::fs::File;
use std::io::{self, Read};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use wire::{Answer, Task};

pub mod wire;

/// The name of the program, which is beside the application.
pub const PROGRAM: &str = "bathynomos-film-reader-ffmpeg";

/// For one answer, from a slow drive on a slow machine.
const LONGEST: Duration = Duration::from_secs(60);
/// For a program that closed its line to end.
const LEAVE: Duration = Duration::from_secs(1);
/// What ends a process when the system is short of memory.
const KILL: i32 = 9;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The film is not to blame: its drive is gone, or the system is short of memory.
    #[error("the film is not read: {0}")]
    Unread(#[from] io::Error),
    #[error("the film does not have it: {0}")]
    Missing(String),
}

/// What is written in a film.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct About {
    pub title: Option<String>,
    /// In seconds.
    pub length: Option<f64>,
    /// Whether its maker gave it an upright cover, as a JPEG or a PNG.
    pub has_cover: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Reads the line until a moment: what comes byte after byte has no more time.
struct Until<'a>(&'a UnixStream, Instant);

impl Read for Until<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(into)
    }
}

/// A film, open in the program until this is dropped.
pub struct Film {
    program: Child,
    line: UnixStream,
}

impl Film {
    pub fn open(program: &Path, film: File) -> io::Result<Self> {
        let (line, other) = UnixStream::pair()?;
        let program = Command::new(program)
            .stdin(film)
            .stdout(Stdio::from(OwnedFd::from(other)))
            .spawn()?;
        Ok(Self { program, line })
    }

    /// What is written in it; [`Error::Missing`] when it is no film.
    pub fn about(&mut self) -> Result<About, Error> {
        match self.ask(Task::About)? {
            (Answer::About(about), _) => Ok(about),
            _ => Err(unexpected()),
        }
    }

    /// The file of the cover that its maker gave it.
    pub fn cover(&mut self) -> Result<Vec<u8>, Error> {
        match self.ask(Task::Cover)? {
            (Answer::Cover, file) => Ok(file),
            _ => Err(unexpected()),
        }
    }

    /// A moment that shows something, the same for every width.
    pub fn telling(&mut self, width: u32) -> Result<Picture, Error> {
        self.picture(Task::Telling { width })
    }

    /// What it shows at `position`, in seconds. The picture is `width` wide, or as the film
    /// when it is not so wide.
    pub fn at(&mut self, position: f64, width: u32) -> Result<Picture, Error> {
        self.picture(Task::At { position, width })
    }

    fn picture(&mut self, task: Task) -> Result<Picture, Error> {
        match self.ask(task)? {
            (Answer::Picture { width, height }, jpeg) => Ok(Picture {
                jpeg,
                width,
                height,
            }),
            _ => Err(unexpected()),
        }
    }

    fn ask(&mut self, task: Task) -> Result<(Answer, Vec<u8>), Error> {
        let answered = wire::send(&mut self.line, &task, &[]);
        let mut line = Until(&self.line, Instant::now() + LONGEST);
        match answered.and_then(|()| wire::receive(&mut line)) {
            Ok(Some((Answer::Missing(reason), _))) => Err(Error::Missing(reason)),
            Ok(Some((Answer::Unread(reason), _))) => Err(io::Error::other(reason).into()),
            Ok(Some(answer)) => Ok(answer),
            Ok(None) => Err(self.end()),
            Err(error) if is_end(&error) => Err(self.end()),
            Err(error) => {
                // What it says next could be the end of this answer.
                self.line.shutdown(Shutdown::Both)?;
                self.program.kill()?;
                Err(error.into())
            }
        }
    }

    /// Why the program is gone.
    fn end(&mut self) -> Error {
        let end = Instant::now() + LEAVE;
        let status = loop {
            match self.program.try_wait() {
                Ok(None) if Instant::now() < end => thread::sleep(LEAVE / 100),
                status => break status,
            }
        };
        match status {
            Ok(None) => Error::Missing("what reads it does not answer any more".into()),
            Ok(Some(status)) if status.signal() == Some(KILL) => {
                io::Error::other("the system ended what reads the film").into()
            }
            Ok(Some(status)) => Error::Missing(format!("what reads it ended: {status}")),
            Err(error) => error.into(),
        }
    }
}

fn is_end(error: &io::Error) -> bool {
    use io::ErrorKind::{BrokenPipe, ConnectionReset, UnexpectedEof};
    [BrokenPipe, ConnectionReset, UnexpectedEof].contains(&error.kind())
}

fn unexpected() -> Error {
    io::Error::other("another answer came").into()
}

impl Drop for Film {
    fn drop(&mut self) {
        // One that has ended cannot be ended. It is awaited, or the system keeps its name.
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn what_comes_byte_after_byte_has_one_delay() -> io::Result<()> {
        let (line, mut other) = UnixStream::pair()?;
        let slow = thread::spawn(move || {
            while other.write_all(b"a").is_ok() {
                thread::sleep(Duration::from_millis(10));
            }
        });
        let start = Instant::now();
        let mut until = Until(&line, start + Duration::from_millis(100));
        assert!(until.read_to_end(&mut Vec::new()).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(line);
        assert!(slow.join().is_ok());
        Ok(())
    }
}
