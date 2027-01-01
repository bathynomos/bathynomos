//! What the console does with the service RetroAchievements, in units of
//! `bathynomos-retroachievements` ([ADR 0090](../../../docs/adr/0090-achievements.md)). None has
//! both the network and the files of the player.

use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Read, Seek as _, Write as _};
use std::os::fd::OwnedFd;
use std::path::Path;

use bathynomos_achievements::talk::{Answer, End, Task};
use rustix::fs::MemfdFlags;

use crate::SystemId;
use crate::games::{Error, Games, Result, absolute_utf8};
use crate::unit::{InstallationPlan, Network, Streams, Termination, UnitName};

const PROGRAM: &str = "/usr/bin/bathynomos-retroachievements";

/// Most bytes of what the service answers in one conversation.
const ANSWERS_LIMIT: u64 = 32 << 20;

/// Most bytes of what it says of a game, its digest.
const OUTPUT_LIMIT: u64 = 4096;

/// Most seconds of processor time that it takes for a game. The largest ones take a few.
const IDENTIFYING_LIMIT: u64 = 60;

/// The digits of a digest.
const DIGITS: usize = 32;

const SIGKILL: i32 = 9;

impl Games {
    /// The digest by which the service knows a game, or none when it can have none. That is the
    /// answer too for a file that crashes the program or keeps it busy without end. `content`
    /// is the game's file; a game of several has the others in `directory`. `cancelled` is
    /// that of [`install`](Self::install), here and in [`talk`](Self::talk).
    pub async fn identify(
        &self,
        system: SystemId,
        content: &Path,
        directory: Option<&Path>,
        cancelled: impl Future<Output = ()>,
    ) -> Result<Option<String>> {
        let content = absolute_utf8(content)?;
        let seen = directory.map(absolute_utf8).transpose()?;
        let (termination, output) = self
            .run(
                &["identify", system.as_str(), content],
                Sees::Game(seen.unwrap_or(content)),
                b"",
                cancelled,
            )
            .await?;
        match termination? {
            Termination::Status(0) => {
                let mut digest = Vec::new();
                output.take(OUTPUT_LIMIT).read_to_end(&mut digest)?;
                Ok(read_digest(&digest))
            }
            // SIGKILL is not the file's doing: memory was short, or the session ended.
            Termination::Signal(signal) if signal != SIGKILL => Ok(None),
            termination => Err(Error::ServiceFailed(termination)),
        }
    }

    /// Holds a conversation with the service, and calls `tell` with each answer once it is
    /// over, cancelled or not: what came is worth keeping. Pictures go in `directory`.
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
                cancelled,
            )
            .await?;
        let end = read_answers(output, &mut tell)?;
        let termination = termination?;
        end.ok_or(Error::ServiceFailed(termination))
    }

    /// Runs the program: how it ended, and what it wrote until then.
    async fn run(
        &self,
        arguments: &[&str],
        sees: Sees<'_>,
        input: &[u8],
        cancelled: impl Future<Output = ()>,
    ) -> Result<(Result<Termination>, File)> {
        let command = [&[PROGRAM], arguments].concat();
        let mut output = memory("output")?;
        let mut task = memory("input")?;
        task.write_all(input)?;
        task.rewind()?;
        let (content_dir, staging_dir, network, file_limit, work_limit) = match sees {
            Sees::Game(files) => (
                Some(files),
                None,
                Network::Apart(&["AF_UNIX"]),
                OUTPUT_LIMIT,
                Some(IDENTIFYING_LIMIT),
            ),
            Sees::Pictures(directory) => {
                (None, Some(directory), Network::Console, ANSWERS_LIMIT, None)
            }
        };
        let plan = InstallationPlan {
            unit: &UnitName::generate_installation(),
            description: "BathynomOS achievements",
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
            file_limit: Some(file_limit),
            work_limit,
            is_shown: false,
            paths: self.paths(),
        };
        let termination = self.run_installation(plan, |_| {}, cancelled).await;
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

/// The digest that the program wrote, unless the file of a game had it write something else.
fn read_digest(output: &[u8]) -> Option<String> {
    let digest = str::from_utf8(output).ok()?.strip_suffix('\n')?;
    let is_digest = digest.len() == DIGITS
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    is_digest.then(|| digest.to_owned())
}

/// Tells the answers of a conversation. None when it was cut before its end, maybe in the
/// middle of a line.
fn read_answers(output: impl Read, tell: &mut impl FnMut(Answer)) -> io::Result<Option<End>> {
    for line in BufReader::new(output).split(b'\n') {
        match serde_json::from_slice(&line?) {
            Ok(Answer::End(end)) => return Ok(Some(end)),
            Ok(answer) => tell(answer),
            Err(_) => break,
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_digest_is_taken_for_one() {
        let digest = "900150983cd24fb0d6963f7d28e17f72";
        assert_eq!(
            read_digest(format!("{digest}\n").as_bytes()).as_deref(),
            Some(digest)
        );
        for output in [
            "",
            "\n",
            digest,
            &format!("{digest}0\n"),
            &format!("{}\n", digest.to_uppercase()),
            &format!("{}\n", "é".repeat(DIGITS / 2)),
        ] {
            assert_eq!(read_digest(output.as_bytes()), None, "{output:?}");
        }
        assert_eq!(read_digest(b"\xff\n"), None);
    }

    #[test]
    fn what_came_before_a_cut_is_told() -> io::Result<()> {
        let output = "{\"picture\":\"p1\"}\n{\"picture\":\"p2\"}\n{\"end\":\"busy\"}\n";
        let read = |output: &str| {
            let mut told = Vec::new();
            let end = read_answers(output.as_bytes(), &mut |answer| told.push(answer))?;
            io::Result::Ok((told, end))
        };
        let picture = |name: &str| Answer::Picture(name.to_owned());
        let both = vec![picture("p1"), picture("p2")];
        assert_eq!(read(output)?, (both.clone(), Some(End::Busy)));
        assert_eq!(read(&output[..output.len() - 3])?, (both, None));
        assert_eq!(read(&output[..25])?, (vec![picture("p1")], None));
        assert_eq!(read("")?, (vec![], None));
        Ok(())
    }
}
