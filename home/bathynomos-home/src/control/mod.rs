//! How the terminal commands speak to the service that runs: over a socket in its directory
//! of data, which only its account and root can open.
//!
//! Each side writes JSON objects, one a line. A command opens a connection, asks one thing and
//! reads answers until it has the one it waits for: an exchange can take several, with more
//! from the command in between. A connection that ends before that is a service that stopped.

mod listener;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bathynomos_book_files::Shelf;
use bathynomos_peer::DeviceKind;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use listener::{Control, Unavailable};

/// The socket, in the directory of data.
const SOCKET: &str = "control.sock";

/// The longest line, its end included. A longer one ends the connection. The devices of the
/// largest list that a home can have fit in one.
const LINE_LENGTH: u64 = 1 << 20;

/// How long one side waits for the other, which answers what it knows at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// What a command asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "kebab-case")]
pub enum Request {
    Status,
    /// Pair with a device of this kind. It goes on until the last answer, or until the command
    /// leaves.
    Pair {
        kind: DeviceKind,
    },
    /// Whether the other device shows the digits of [`Answer::Compare`].
    Compared {
        are_the_same: bool,
    },
    Devices,
    /// The books of the directory that the owner names: an [`Answer::Series`] for each series,
    /// followed by an [`Answer::Book`] for each of its books, then [`Answer::NoMoreBooks`].
    Books,
    /// Choose the player who reads on an application. Both are named, or by the start of the key of
    /// the one and of an id of the other.
    ChooseReader {
        device: String,
        player: String,
    },
    /// Take out of the home the device that this names, or whose key begins so.
    Remove {
        device: String,
    },
}

/// What the service answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum Answer {
    Status(Status),
    /// The device can find the service now.
    Waiting,
    /// The digits that the device of this name has to show too.
    Compare {
        digits: String,
        name: String,
    },
    Paired {
        name: String,
        /// The players among whom its reader is to be chosen, if it needs one.
        players: Vec<String>,
    },
    /// This player reads on this device from now on.
    Reads {
        device: String,
        player: String,
    },
    Devices {
        devices: Vec<Device>,
    },
    Series(Series),
    Book(Book),
    NoMoreBooks,
    /// The device is out. Those of `kept` were in the home by its word, and stay by that of
    /// the service.
    Removed {
        name: String,
        kept: Vec<String>,
    },
    /// The request failed, and nothing follows.
    Failed {
        /// A sentence for the person at the terminal.
        reason: String,
    },
}

/// A device of the home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    pub kind: DeviceKind,
    /// The key that names it, in hexadecimal digits.
    pub key: String,
    pub is_connected: bool,
    /// Whether the players have yet to say on a console if it stays.
    pub is_undecided: bool,
    /// The player who reads on it, for an application.
    pub reader: Option<String>,
    /// Whether that player is to be chosen.
    pub needs_a_reader: bool,
}

/// Books that go together, or one that is alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Series {
    pub title: String,
    /// Such as "Omnibus".
    pub edition: Option<String>,
    pub shelf: Shelf,
    pub authors: Vec<String>,
    pub year: Option<i16>,
}

/// A book of a series. What nothing tells is empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    /// Its first file, below the directory of books.
    pub path: String,
    pub number: String,
    /// Whether the number is that of a chapter, and not of a volume.
    pub is_chapter: bool,
    pub title: String,
}

/// The directory of books.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Books {
    pub directory: PathBuf,
    /// How many there are, once a look has found them.
    pub count: usize,
    /// Why none can be read, a sentence for the person at the terminal.
    pub refused: Option<String>,
}

/// The state of the service that runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub name: String,
    pub data: PathBuf,
    /// Bytes that it can still store.
    pub room: u64,
    pub games: Option<PathBuf>,
    pub books: Option<Books>,
    /// The UDP port on which it listens, once it does.
    pub port: Option<u16>,
    /// The ranges of addresses that it answers besides the network of the home.
    pub networks: Vec<String>,
}

/// Why a command got no answer.
#[derive(Debug, thiserror::Error)]
pub enum Unanswered {
    #[error("no home service runs on {0}. If its data is elsewhere, name it with --data")]
    NotRunning(PathBuf),
    #[error("only root and the account of the home service can speak to it")]
    NotAllowed,
    #[error("cannot speak to the home service: {0}")]
    Io(#[from] io::Error),
    #[error("the home service stopped before it answered")]
    Stopped,
}

/// One side of a connection.
#[derive(Debug)]
pub struct Connection {
    stream: BufReader<UnixStream>,
}

impl Connection {
    fn new(stream: UnixStream) -> io::Result<Self> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        Ok(Self {
            stream: BufReader::new(stream),
        })
    }

    /// Opens a connection to the service whose directory of data is `data`.
    pub fn open(data: &Path) -> Result<Self, Unanswered> {
        let stream =
            UnixStream::connect(data.join(SOCKET)).map_err(|error| match error.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                    Unanswered::NotRunning(data.to_owned())
                }
                io::ErrorKind::PermissionDenied => Unanswered::NotAllowed,
                _ => Unanswered::Io(error),
            })?;
        Ok(Self::new(stream)?)
    }

    /// Waits for the other side as long as it takes, for what a person does. The end of the
    /// connection still ends the wait.
    pub fn wait_for_a_person(&self) -> io::Result<()> {
        self.stream.get_ref().set_read_timeout(None)
    }

    /// Another end of the same connection, which only writes.
    pub fn writer(&self) -> io::Result<Self> {
        Ok(Self {
            stream: BufReader::new(self.stream.get_ref().try_clone()?),
        })
    }

    /// Asks `request` and gives the first answer.
    pub fn ask(&mut self, request: &Request) -> Result<Answer, Unanswered> {
        self.send(request)?;
        self.receive()?.ok_or(Unanswered::Stopped)
    }

    /// Writes one line.
    pub fn send<T: Serialize>(&mut self, message: &T) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        self.stream.get_mut().write_all(&line)
    }

    /// Reads one line, or nothing if the other side has ended the connection.
    pub fn receive<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        let mut line = Vec::new();
        self.stream
            .by_ref()
            .take(LINE_LENGTH)
            .read_until(b'\n', &mut line)?;
        if line.is_empty() {
            return Ok(None);
        }
        if line.pop() != Some(b'\n') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a line is cut short or too long",
            ));
        }
        Ok(Some(serde_json::from_slice(&line)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Outcome = Result<(), Box<dyn std::error::Error>>;

    fn pair() -> io::Result<(Connection, UnixStream)> {
        let (one, other) = UnixStream::pair()?;
        Ok((Connection::new(one)?, other))
    }

    #[test]
    fn a_connection_carries_several_answers_to_one_request() -> Outcome {
        let (mut command, other) = pair()?;
        let mut service = Connection::new(other)?;
        command.send(&Request::Status)?;
        assert_eq!(service.receive()?, Some(Request::Status));
        let answers = ["one", "two\nlines"].map(|reason| Answer::Failed {
            reason: reason.to_owned(),
        });
        for answer in &answers {
            service.send(answer)?;
        }
        drop(service);
        for answer in answers {
            assert_eq!(command.receive()?, Some(answer));
        }
        assert_eq!(command.receive::<Answer>()?, None);
        Ok(())
    }

    #[test]
    fn a_line_is_an_object_that_names_what_it_is() -> Outcome {
        assert_eq!(
            serde_json::to_string(&Request::Status)?,
            r#"{"request":"status"}"#
        );
        let answer = Answer::Failed {
            reason: "No".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&answer)?,
            r#"{"answer":"failed","reason":"No"}"#
        );
        Ok(())
    }

    #[test]
    fn a_line_that_is_not_whole_or_not_known_is_an_error() -> Outcome {
        for line in [
            r#"{"request":"status"}"#,
            "{\"request\":\"dance\"}\n",
            "\n",
            "\u{fffd}\n",
        ] {
            let (mut service, mut command) = pair()?;
            command.write_all(line.as_bytes())?;
            drop(command);
            assert!(service.receive::<Request>().is_err(), "{line:?}");
        }
        Ok(())
    }

    #[test]
    fn a_line_without_end_is_not_kept() -> Outcome {
        let (mut service, mut command) = pair()?;
        let line = io::repeat(b' ').take(2 * LINE_LENGTH);
        let writer = std::thread::spawn(move || io::copy(&mut { line }, &mut command));
        assert!(service.receive::<Request>().is_err());
        drop(service);
        assert!(writer.join().is_ok_and(|written| written.is_err()));
        Ok(())
    }
}
