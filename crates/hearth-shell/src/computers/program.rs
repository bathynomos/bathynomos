//! `hearth-computer`, started for one question at a time, and what it answers: JSON, a line
//! for each answer. It reads what other machines send, so nothing that it writes is trusted.

use std::collections::HashSet;
use std::io::{self, ErrorKind, PipeReader, Read as _};
use std::net::SocketAddr;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::time::Duration;

use async_io::Async;
use futures_util::future::{self, BoxFuture, Either};
use hearth_games::{Games, Inquiry, Termination};
use hearth_library::sanitize_title;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tracing::{error, warn};

/// Where the image has the program.
pub const PROGRAM: &str = "/usr/lib/hearth/hearth-computer";

/// What a computer calls the console while it waits for the digits.
const CONSOLE: &str = "Hearth";

/// Most bytes that an answer has, all its lines together.
const ANSWER_LIMIT: usize = 1024 * 1024;

/// Most games read of a computer, and most computers of a network.
const GAMES_LIMIT: usize = 1000;
const COMPUTERS_LIMIT: usize = 100;

/// How long the program can take, a little more than it gives itself.
const LIMIT: Duration = Duration::from_secs(30);
const WAKE_LIMIT: Duration = Duration::from_secs(90);
const PAIRING_LIMIT: Duration = Duration::from_secs(5 * 60 + 30);

/// The name of a cover in its directory.
const COVER: &str = "cover.png";

/// A question: the arguments of the program, and the directories that it reads and writes.
#[derive(Debug, Clone)]
pub struct Question {
    pub arguments: Vec<String>,
    pub reads: Option<PathBuf>,
    pub writes: Option<PathBuf>,
    pub limit: Duration,
}

/// What runs the program. Dropping the future ends it.
pub trait Runner: Send + Sync {
    /// Runs the program to its end, with `answers` as its standard output.
    fn run(
        &self,
        question: Question,
        answers: OwnedFd,
    ) -> BoxFuture<'_, hearth_games::Result<Termination>>;
}

/// Runs the program in units of the console.
#[derive(Debug)]
pub struct Units {
    pub games: Games,
    pub program: PathBuf,
}

impl Runner for Units {
    fn run(
        &self,
        question: Question,
        answers: OwnedFd,
    ) -> BoxFuture<'_, hearth_games::Result<Termination>> {
        Box::pin(async move {
            let inquiry = Inquiry {
                program: &self.program,
                arguments: question.arguments,
                reads: question.reads.as_deref(),
                writes: question.writes.as_deref(),
                answers,
                limit: question.limit,
            };
            self.games.inquire(inquiry).await
        })
    }
}

/// Why the program did not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    /// Status 3: no computer answers.
    Unreachable,
    /// Status 4: the computer no longer knows the console.
    NotPaired,
    /// Status 5: another computer answers in its place.
    OtherComputer,
    /// Status 6: the digits typed on the computer were others.
    WrongDigits,
    /// Status 7: nobody typed the digits in time.
    Expired,
    /// Anything else, which is logged.
    Other,
}

/// A computer that answers on the network.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Found {
    pub name: String,
    pub address: SocketAddr,
}

/// A paired computer that answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub(super) struct Status {
    /// Where it answers now.
    pub address: SocketAddr,
    /// The number of the game that is open on it.
    pub open: Option<u32>,
}

/// A game that a computer offers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Offer {
    pub number: u32,
    pub title: String,
}

#[derive(Deserialize)]
struct Digits {
    digits: String,
}

/// The program, by its questions.
pub(super) struct Program(pub Box<dyn Runner>);

impl Program {
    /// The computers of the network, by name.
    pub async fn find(&self) -> Result<Vec<Found>, Failure> {
        let arguments = vec!["find".to_owned()];
        let mut found: Vec<Found> = self.answer(arguments, None, LIMIT).await?;
        found.truncate(COMPUTERS_LIMIT);
        for computer in &mut found {
            computer.name = sanitize_title(&computer.name);
            if computer.name.is_empty() {
                computer.name = computer.address.ip().to_string();
            }
        }
        Ok(found)
    }

    /// Pairs with the computer at `address`, which is then in `directory`. Calls `on_digits`
    /// with what to type on it.
    pub async fn pair(
        &self,
        address: SocketAddr,
        directory: &Path,
        on_digits: impl Fn(String),
    ) -> Result<(), Failure> {
        let mut arguments = vec!["pair".to_owned()];
        arguments.extend(["--address".to_owned(), address.to_string()]);
        arguments.extend(["--console".to_owned(), CONSOLE.to_owned()]);
        arguments.extend(directory_argument(directory)?);
        let question = Question {
            arguments,
            reads: None,
            writes: Some(directory.to_owned()),
            limit: PAIRING_LIMIT,
        };
        self.ask(question, |line| {
            // The last line, which says that it is done, has none.
            if let Ok(Digits { digits }) = serde_json::from_slice(line)
                && digits.len() == 4
                && digits.bytes().all(|digit| digit.is_ascii_digit())
            {
                on_digits(digits);
            }
        })
        .await
    }

    pub async fn status(&self, computer: &Path) -> Result<Status, Failure> {
        self.answer_of("status", computer, LIMIT).await
    }

    /// Wakes a computer, and answers once it does.
    pub async fn wake(&self, computer: &Path) -> Result<Status, Failure> {
        self.answer_of("wake", computer, WAKE_LIMIT).await
    }

    /// What a computer offers, in its order.
    pub async fn games(&self, computer: &Path) -> Result<Vec<Offer>, Failure> {
        let mut games: Vec<Offer> = self.answer_of("games", computer, LIMIT).await?;
        let mut numbers = HashSet::new();
        for game in &mut games {
            game.title = sanitize_title(&game.title);
        }
        games.retain(|game| !game.title.is_empty() && numbers.insert(game.number));
        games.truncate(GAMES_LIMIT);
        Ok(games)
    }

    /// Writes the cover of a game in `directory`, and returns its file.
    pub async fn cover(
        &self,
        computer: &Path,
        number: u32,
        directory: &Path,
    ) -> Result<PathBuf, Failure> {
        let file = directory.join(COVER);
        let mut arguments = vec!["cover".to_owned()];
        arguments.extend(directory_argument(computer)?);
        arguments.extend(["--game".to_owned(), number.to_string()]);
        arguments.extend(["--output".to_owned(), utf8(&file)?]);
        let question = Question {
            arguments,
            reads: Some(computer.to_owned()),
            writes: Some(directory.to_owned()),
            limit: LIMIT,
        };
        self.ask(question, |_| {}).await?;
        Ok(file)
    }

    /// Closes a game, if it is the one open.
    pub async fn close(&self, computer: &Path, number: u32) -> Result<(), Failure> {
        let mut arguments = vec!["close".to_owned()];
        arguments.extend(directory_argument(computer)?);
        arguments.extend(["--game".to_owned(), number.to_string()]);
        let question = Question {
            arguments,
            reads: Some(computer.to_owned()),
            writes: None,
            limit: LIMIT,
        };
        self.ask(question, |_| {}).await
    }

    async fn answer_of<T: DeserializeOwned>(
        &self,
        question: &str,
        computer: &Path,
        limit: Duration,
    ) -> Result<T, Failure> {
        let mut arguments = vec![question.to_owned()];
        arguments.extend(directory_argument(computer)?);
        self.answer(arguments, Some(computer), limit).await
    }

    /// The one answer to a question that has one.
    async fn answer<T: DeserializeOwned>(
        &self,
        arguments: Vec<String>,
        reads: Option<&Path>,
        limit: Duration,
    ) -> Result<T, Failure> {
        let question = Question {
            arguments,
            reads: reads.map(Path::to_owned),
            writes: None,
            limit,
        };
        let mut answer = None;
        self.ask(question, |line| answer = Some(serde_json::from_slice(line)))
            .await?;
        match answer {
            Some(Ok(answer)) => Ok(answer),
            Some(Err(error)) => {
                error!(%error, "hearth-computer gave an answer that cannot be read");
                Err(Failure::Other)
            }
            None => {
                error!("hearth-computer gave no answer");
                Err(Failure::Other)
            }
        }
    }

    /// Asks a question, and calls `on_line` with each line of the answer as it comes.
    async fn ask(&self, question: Question, on_line: impl FnMut(&[u8])) -> Result<(), Failure> {
        let asked = question.arguments.first().cloned().unwrap_or_default();
        let ended = self.run(question, on_line).await;
        let failure = match ended {
            Ok(Termination::Status(0)) => return Ok(()),
            Ok(Termination::Status(3)) => Failure::Unreachable,
            Ok(Termination::Status(4)) => Failure::NotPaired,
            Ok(Termination::Status(5)) => Failure::OtherComputer,
            Ok(Termination::Status(6)) => Failure::WrongDigits,
            Ok(Termination::Status(7)) => Failure::Expired,
            _ => Failure::Other,
        };
        warn!(asked, ?failure, ?ended, "hearth-computer did not answer");
        Err(failure)
    }

    async fn run(
        &self,
        question: Question,
        on_line: impl FnMut(&[u8]),
    ) -> hearth_games::Result<Termination> {
        let (read, write) = io::pipe()?;
        let answers = Async::new(read)?;
        let mut lines = Lines::new(on_line);
        let run = self.0.run(question, write.into());
        let read = async {
            loop {
                match lines.read(&answers).await {
                    Ok(true) => {}
                    // The end of the output is not that of the program, whose status counts.
                    Ok(false) => future::pending().await,
                    Err(error) => return error,
                }
            }
        };
        let ended = match future::select(run, pin!(read)).await {
            Either::Left((ended, _)) => ended?,
            Either::Right((error, _)) => return Err(error.into()),
        };
        lines.finish(answers.get_ref())?;
        Ok(ended)
    }
}

fn utf8(path: &Path) -> Result<String, Failure> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        error!(path = %path.display(), "a path that cannot be given to hearth-computer");
        Failure::Other
    })
}

fn directory_argument(directory: &Path) -> Result<[String; 2], Failure> {
    Ok(["--directory".to_owned(), utf8(directory)?])
}

/// Cuts an answer in lines.
struct Lines<F> {
    on_line: F,
    /// The start of a line whose end has yet to come.
    line: Vec<u8>,
    read: usize,
}

impl<F: FnMut(&[u8])> Lines<F> {
    fn new(on_line: F) -> Self {
        Self {
            on_line,
            line: Vec::new(),
            read: 0,
        }
    }

    /// Waits for more of the answer; false at its end.
    async fn read(&mut self, answers: &Async<PipeReader>) -> io::Result<bool> {
        let mut bytes = [0; 4096];
        let read = answers
            .read_with(|mut answers| answers.read(&mut bytes))
            .await?;
        self.take(&bytes[..read])?;
        Ok(read > 0)
    }

    /// Takes what the program left in the pipe when it ended, which something else may still
    /// hold open.
    fn finish(mut self, mut answers: &PipeReader) -> io::Result<()> {
        let mut bytes = [0; 4096];
        loop {
            match answers.read(&mut bytes) {
                Ok(0) => break,
                Ok(read) => self.take(&bytes[..read])?,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
            }
        }
        if !self.line.is_empty() {
            (self.on_line)(&self.line);
        }
        Ok(())
    }

    fn take(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.read += bytes.len();
        if self.read > ANSWER_LIMIT {
            return Err(io::Error::other("the answer is too long"));
        }
        for part in bytes.split_inclusive(|&byte| byte == b'\n') {
            match part.strip_suffix(b"\n") {
                Some(end) => {
                    self.line.extend(end);
                    (self.on_line)(&self.line);
                    self.line.clear();
                }
                None => self.line.extend(part),
            }
        }
        Ok(())
    }
}
