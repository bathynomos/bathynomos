//! What the console does with the service RetroAchievements, in units of
//! `bathynomos-retroachievements` ([ADR 0090](../../../docs/adr/0090-achievements.md)). None has
//! both the network and the files of the player.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read as _, Seek as _, Write as _};
use std::os::fd::OwnedFd;
use std::path::Path;

use bathynomos_achievements::talk::{Answer, End, Task};
use rustix::fs::MemfdFlags;

use crate::games::{Error, Games, Result, absolute_utf8};
use crate::unit::{InstallationPlan, Network, Streams, Termination, UnitName};
use crate::{Exit, SystemId};

const PROGRAM: &str = "/usr/bin/bathynomos-retroachievements";

/// Most bytes of what the service answers in one conversation.
const ANSWERS_LIMIT: u64 = 64 << 20;

const SIGKILL: i32 = 9;

/// More than the digits of a digest.
const DIGEST_LIMIT: u64 = 64;

impl Games {
    /// The digest by which the service knows a game: none when it can have none, which a file
    /// that takes the program over or crashes it has either. `content` is the game's file, in
    /// `directory`, which has the others of a game of several. `cancelled` is that of
    /// [`install`](Self::install), here and in [`talk`](Self::talk).
    pub async fn identify(
        &self,
        system: SystemId,
        content: &Path,
        directory: Option<&Path>,
        cancelled: impl Future<Output = ()>,
    ) -> Result<Option<String>> {
        let content = absolute_utf8(content)?;
        let directory = absolute_utf8(directory.unwrap_or(Path::new(content)))?;
        let arguments = ["identify", system.as_str(), content];
        let sees = Sees::Game(directory);
        let (termination, output) = self
            .run(&arguments, sees, b"", DIGEST_LIMIT, cancelled)
            .await?;
        match termination {
            Termination::Status(0) => {
                let mut digest = String::new();
                output.take(DIGEST_LIMIT).read_to_string(&mut digest)?;
                let digest = digest.trim_end();
                Ok((!digest.is_empty()).then(|| digest.to_owned()))
            }
            // Not killed for want of memory or by the end of the session: it crashed.
            Termination::Signal(signal) if signal != SIGKILL => Ok(None),
            termination => Err(Error::InstallationFailed(Exit::Crashed(termination))),
        }
    }

    /// Holds a conversation with the service, and calls `tell` with each answer once it is
    /// over. What came before a failure is told too. Pictures go in `directory`.
    pub async fn talk(
        &self,
        task: &Task,
        directory: &Path,
        mut tell: impl FnMut(Answer),
        cancelled: impl Future<Output = ()>,
    ) -> Result<End> {
        let directory = absolute_utf8(directory)?;
        let task = serde_json::to_vec(task).map_err(io::Error::from)?;
        let (termination, output) = self
            .run(
                &["talk", directory],
                Sees::Pictures(directory),
                &task,
                ANSWERS_LIMIT,
                cancelled,
            )
            .await?;
        for line in BufReader::new(output).lines() {
            match serde_json::from_str(&line?) {
                Ok(Answer::End(end)) => return Ok(end),
                Ok(answer) => tell(answer),
                // The program was cut in the middle of a line.
                Err(_) => break,
            }
        }
        Err(Error::InstallationFailed(Exit::Crashed(termination)))
    }

    /// Runs the program to its end: how it ended, and what it wrote, `limit` bytes at most.
    async fn run(
        &self,
        arguments: &[&str],
        sees: Sees<'_>,
        input: &[u8],
        limit: u64,
        cancelled: impl Future<Output = ()>,
    ) -> Result<(Termination, File)> {
        let command = [&[PROGRAM], arguments].concat();
        let mut output = memory("output")?;
        let mut task = memory("input")?;
        task.write_all(input)?;
        task.rewind()?;
        let (content_dir, staging_dir, network) = match sees {
            Sees::Game(directory) => (Some(directory), None, Network::Apart(&["AF_UNIX"])),
            Sees::Pictures(directory) => (None, Some(directory), Network::Console),
        };
        let plan = InstallationPlan {
            unit: &UnitName::generate_installation(),
            program: PROGRAM,
            command: command.into_iter().map(str::to_owned).collect(),
            engine: None,
            files: &[],
            content_dir,
            staging_dir,
            streams: Some(Streams {
                input: task.into(),
                output: output.try_clone()?.into(),
            }),
            network,
            file_limit: Some(limit),
            is_shown: false,
            paths: self.paths(),
        };
        let termination = self.run_installation(plan, |_| {}, cancelled).await?;
        output.rewind()?;
        Ok((termination, output))
    }
}

/// What the program sees of the player's files.
enum Sees<'a> {
    /// Those of a game, or its file, which it only reads.
    Game(&'a str),
    /// The directory of the pictures, which it writes.
    Pictures(&'a str),
}

/// A file in memory: what goes through it, secrets included, is never on the storage.
fn memory(name: &str) -> io::Result<File> {
    let file: OwnedFd = rustix::fs::memfd_create(name, MemfdFlags::CLOEXEC)?;
    Ok(file.into())
}
