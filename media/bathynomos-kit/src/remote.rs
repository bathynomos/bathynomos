//! A file that stays on its server, read as one of the disk is.

use std::io::{self, Read, Seek, SeekFrom};
use std::thread;
use std::time::{Duration, Instant};

use tracing::debug;

use crate::copying::{Halt, Part};

/// How much is asked for at once, in bytes: a server may cut an answer that waits for a
/// listener who is slower.
const STEP: u64 = 4 << 20;
/// How long a server that is gone is waited for.
const PATIENCE: Duration = Duration::from_secs(30);
const REST: Duration = Duration::from_secs(1);

/// `F` asks for a part, as [`Part::request`] does.
pub struct Remote<F> {
    ask: F,
    place: u64,
    /// Once the server has answered: the size of the file, and its version.
    known: Option<(u64, Option<String>)>,
    /// What comes from `place` on, until the end of a part.
    answer: Option<Box<dyn Read + Send>>,
}

impl<F: FnMut(u64, u64, Option<&str>) -> Result<Part, Halt>> Remote<F> {
    pub fn new(ask: F) -> Self {
        Self {
            ask,
            place: 0,
            known: None,
            answer: None,
        }
    }

    /// Has the server give what is at the place. It fails if the file is no more the one that
    /// was begun.
    fn open(&mut self) -> Result<(), Halt> {
        let version = self.known.as_ref().and_then(|(_, it)| it.as_deref());
        let part = (self.ask)(self.place, STEP, version)?;
        let now = (part.size, part.version);
        let is_same = self.known.as_ref().is_none_or(|known| *known == now);
        if part.start != self.place || !is_same {
            return Err(Halt::Gone);
        }
        self.known = Some(now);
        self.answer = Some(part.content);
        Ok(())
    }

    /// Does this, again and again as long as the server may come back.
    fn insist<T>(&mut self, mut act: impl FnMut(&mut Self) -> Result<T, Halt>) -> io::Result<T> {
        let since = Instant::now();
        loop {
            let error = match act(self) {
                Ok(done) => return Ok(done),
                Err(error) => error,
            };
            self.answer = None;
            let may_be_back = match &error {
                Halt::Short(_) => true,
                Halt::Server(error) => error.is_absence(),
                _ => false,
            };
            if !may_be_back || since.elapsed() >= PATIENCE {
                return Err(io::Error::other(error));
            }
            debug!(%error, "a server is asked again");
            thread::sleep(REST);
        }
    }

    fn size(&mut self) -> io::Result<u64> {
        if let Some((size, _)) = self.known {
            return Ok(size);
        }
        self.insist(Self::open)?;
        let known = self.known.as_ref();
        known
            .map(|(size, _)| *size)
            .ok_or(io::ErrorKind::NotFound.into())
    }

    fn next(&mut self, into: &mut [u8]) -> Result<usize, Halt> {
        let is_new = self.answer.is_none();
        if is_new {
            self.open()?;
        }
        let Some(answer) = &mut self.answer else {
            return Ok(0);
        };
        let count = answer.read(into).map_err(Halt::Short)?;
        if count == 0 {
            self.answer = None;
            if is_new {
                return Err(Halt::Short(io::ErrorKind::UnexpectedEof.into()));
            }
        }
        Ok(count)
    }
}

impl<F: FnMut(u64, u64, Option<&str>) -> Result<Part, Halt>> Read for Remote<F> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if into.is_empty() || self.place >= self.size()? {
            return Ok(0);
        }
        let mut count = 0;
        // The end of a part is not that of the file.
        while count == 0 {
            count = self.insist(|this| this.next(into))?;
        }
        self.place += count as u64;
        Ok(count)
    }
}

impl<F: FnMut(u64, u64, Option<&str>) -> Result<Part, Halt>> Seek for Remote<F> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::Current(by) => self.place.checked_add_signed(by),
            SeekFrom::End(by) => self.size()?.checked_add_signed(by),
        };
        let place = place.ok_or(io::ErrorKind::InvalidInput)?;
        if place != self.place {
            self.place = place;
            self.answer = None;
        }
        Ok(place)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::http::Error;

    const SIZE: u64 = STEP + 1000;

    fn byte(place: u64) -> u8 {
        (place % 251) as u8
    }

    fn part(start: u64, length: u64, version: &str) -> Part {
        let content: Vec<_> = (start..SIZE.min(start + length)).map(byte).collect();
        Part {
            start,
            size: SIZE,
            version: Some(version.to_owned()),
            content: Box::new(io::Cursor::new(content)),
        }
    }

    #[test]
    fn a_file_is_read_whole_part_after_part_and_from_any_place() -> io::Result<()> {
        let asked = RefCell::new(Vec::new());
        let mut remote = Remote::new(|start, length, _| {
            asked.borrow_mut().push(start);
            Ok(part(start, length, "a"))
        });
        let mut content = Vec::new();
        remote.read_to_end(&mut content)?;
        assert!(content.into_iter().eq((0..SIZE).map(byte)));
        assert_eq!(*asked.borrow(), [0, STEP]);
        remote.seek(SeekFrom::End(-10))?;
        let mut end = Vec::new();
        remote.read_to_end(&mut end)?;
        assert!(end.into_iter().eq((SIZE - 10..SIZE).map(byte)));
        Ok(())
    }

    #[test]
    fn a_server_that_was_gone_for_a_moment_is_asked_again() -> io::Result<()> {
        let mut is_gone = true;
        let mut remote = Remote::new(|start, length, _| {
            if std::mem::take(&mut is_gone) {
                return Err(Error::Starting.into());
            }
            Ok(part(start, length, "a"))
        });
        let mut content = [0; 3];
        remote.read_exact(&mut content)?;
        assert_eq!(content, [0, 1, 2]);
        Ok(())
    }

    #[test]
    fn another_file_in_its_place_is_not_mixed_with_it() -> io::Result<()> {
        let mut versions = ["a", "b"].into_iter();
        let mut remote = Remote::new(|start, length, _| {
            Ok(part(start, length, versions.next().unwrap_or_default()))
        });
        remote.read_exact(&mut [0; 3])?;
        remote.seek(SeekFrom::Start(900))?;
        assert!(remote.read(&mut [0; 3]).is_err());
        Ok(())
    }
}
