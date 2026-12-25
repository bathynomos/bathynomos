//! The checks of inquiry units.

use std::fs::{self, File};
use std::io::Read as _;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::time::Duration;

use hearth_games::{Error, Inquiry, Termination};

use super::{Outcome, Run, fail, within};

/// More than an inquiry of these checks takes, start and end included.
const PATIENCE: Duration = Duration::from_secs(10);

impl Run {
    pub(super) async fn inquiries(&mut self) {
        let outcome = self.answered().await;
        self.record("inquiry", outcome);
        let outcome = self.too_long().await;
        self.record("inquiry-too-long", outcome);
        let outcome = self.dropped().await;
        self.record("inquiry-dropped", outcome);
        self.clean_up();
    }

    /// Runs `script` with the directories `asked`, which holds a file, and `written`.
    async fn inquire(
        &self,
        script: &str,
        answers: OwnedFd,
        limit: Duration,
    ) -> Result<Termination, Error> {
        let (reads, writes) = self.inquiry_dirs();
        for directory in [&reads, &writes, &self.root.join("unseen")] {
            fs::create_dir_all(directory)?;
        }
        fs::write(reads.join("key"), "key")?;
        self.games
            .inquire(Inquiry {
                program: "/usr/bin/sh".as_ref(),
                arguments: vec!["-c".to_owned(), script.to_owned()],
                reads: Some(&reads),
                writes: Some(&writes),
                answers,
                limit,
            })
            .await
    }

    fn inquiry_dirs(&self) -> (PathBuf, PathBuf) {
        (self.root.join("asked"), self.root.join("written"))
    }

    /// The program has the network of the console and its two directories, and only what it
    /// writes on its standard output is an answer.
    async fn answered(&self) -> Outcome {
        let (reads, writes) = self.inquiry_dirs();
        let script = format!(
            "echo noise >&2
             readlink /proc/self/ns/net
             cat {reads}/key > {writes}/copy
             test -e {reads}/new || touch {reads}/new 2>/dev/null && echo 'the key can be replaced'
             test -e {root}/unseen && echo 'the rest is seen'
             exit 5",
            reads = reads.display(),
            writes = writes.display(),
            root = self.root.display(),
        );
        let (read, write) = rustix::pipe::pipe().map_err(fail)?;
        let inquiry = self.inquire(&script, write, PATIENCE);
        match within(PATIENCE, inquiry).await?.map_err(fail)? {
            Termination::Status(5) => {}
            other => return Err(format!("ended with {other:?}")),
        }
        let mut answers = [0; 1024];
        let length = File::from(read).read(&mut answers).map_err(fail)?;
        let answers = String::from_utf8_lossy(&answers[..length]).into_owned();
        let network = fs::read_link("/proc/self/ns/net").map_err(fail)?;
        if answers.trim_end() != network.to_string_lossy() {
            return Err(format!("answered {answers:?}"));
        }
        if fs::read(writes.join("copy")).map_err(fail)? != b"key" {
            return Err("wrote something else".to_owned());
        }
        self.no_unit_left()
    }

    async fn too_long(&self) -> Outcome {
        let (_read, write) = rustix::pipe::pipe().map_err(fail)?;
        let inquiry = self.inquire("sleep 60", write, Duration::from_secs(1));
        match within(PATIENCE, inquiry).await?.map_err(fail)? {
            Termination::Signal(_) => self.no_unit_left(),
            other => Err(format!("ended with {other:?}")),
        }
    }

    /// The unit of an inquiry that nobody waits for ends.
    async fn dropped(&self) -> Outcome {
        let (_read, write) = rustix::pipe::pipe().map_err(fail)?;
        let inquiry = self.inquire("sleep 60", write, PATIENCE);
        if within(Duration::from_secs(1), inquiry).await.is_ok() {
            return Err("an endless inquiry ended".to_owned());
        }
        async_io::Timer::after(Duration::from_secs(2)).await;
        self.no_unit_left()
    }
}
