//! What passes between an application and the program that reads a film for it: a message
//! for each task, and one for each answer, which may come with a file.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::About;

/// Of a message, in bytes: a title is short.
const LONGEST: u32 = 64 << 10;
/// Of a file, in bytes: that of a cover.
const LARGEST: u32 = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Task {
    About,
    Cover,
    Telling { width: u32 },
    At { position: f64, width: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    About(About),
    /// Comes with its file.
    Cover,
    /// Comes with its file, a JPEG.
    Picture {
        width: u32,
        height: u32,
    },
    /// The film does not have it.
    Missing(String),
    /// The film could not be read.
    Unread(String),
}

/// Sends a message with a `file`, which may be empty.
pub fn send(line: &mut impl Write, message: &impl Serialize, file: &[u8]) -> io::Result<()> {
    let message = serde_json::to_vec(message)?;
    for (part, most) in [(&message[..], LONGEST), (file, LARGEST)] {
        let length = u32::try_from(part.len()).ok().filter(|it| *it <= most);
        let length = length.ok_or_else(|| io::Error::other("the message is too long"))?;
        line.write_all(&length.to_le_bytes())?;
    }
    line.write_all(&message)?;
    line.write_all(file)
}

/// `None` once the other end is gone.
pub fn receive<M: for<'a> Deserialize<'a>>(
    line: &mut impl Read,
) -> io::Result<Option<(M, Vec<u8>)>> {
    let Some(length) = length(line)? else {
        return Ok(None);
    };
    let of_file = self::length(line)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    if length > LONGEST || of_file > LARGEST {
        return Err(io::Error::other("the message is too long"));
    }
    let message = serde_json::from_slice(&read(line, length)?)?;
    Ok(Some((message, read(line, of_file)?)))
}

fn length(line: &mut impl Read) -> io::Result<Option<u32>> {
    let mut length = [0; 4];
    // The end may only come between two messages.
    if line.read(&mut length[..1])? == 0 {
        return Ok(None);
    }
    line.read_exact(&mut length[1..])?;
    Ok(Some(u32::from_le_bytes(length)))
}

fn read(line: &mut impl Read, length: u32) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    line.take(length.into()).read_to_end(&mut bytes)?;
    if bytes.len() < length as usize {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_comes_with_its_file() -> io::Result<()> {
        let mut line = Vec::new();
        send(&mut line, &Answer::Cover, b"JPEG")?;
        send(&mut line, &Task::About, &[])?;
        let line = &mut &line[..];
        assert_eq!(receive(line)?, Some((Answer::Cover, b"JPEG".to_vec())));
        assert_eq!(receive(line)?, Some((Task::About, Vec::new())));
        assert_eq!(receive::<Task>(line)?, None);
        Ok(())
    }

    #[test]
    fn a_message_that_is_cut_or_too_long_is_refused() -> io::Result<()> {
        let mut line = Vec::new();
        send(&mut line, &Answer::Cover, b"JPEG")?;
        for length in 1..line.len() {
            assert!(receive::<Answer>(&mut &line[..length]).is_err(), "{length}");
        }
        let long = [u32::MAX.to_le_bytes(); 2].concat();
        assert!(receive::<Answer>(&mut &long[..]).is_err());
        Ok(())
    }
}
