//! Reading a file made by strangers in a process that can do nothing else. A damaged file, or
//! one made for it, can make what reads it crash, take all memory or worse: only that process
//! suffers from it, and its end says that the file is damaged.

mod confinement;
#[cfg(target_os = "linux")]
mod files;

use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub use confinement::{confine, standard_input};
#[cfg(target_os = "linux")]
pub use files::leave_files;

/// How often the end of the process is looked for. A file takes about as long.
const POLL: Duration = Duration::from_millis(5);

/// A program that reads one file, its standard input, and writes what it holds. It calls
/// [`confine`] before anything else.
#[derive(Debug, Clone, Copy)]
pub struct Reader<'a> {
    pub program: &'a Path,
    /// What it is asked to do, its only argument.
    pub task: &'a str,
    /// The most that it may write, in bytes. More of it is not read.
    pub most: u64,
    /// How long it may take in all: one that waits takes no processor time.
    pub deadline: Duration,
}

/// How a process ended, and what it wrote.
#[derive(Debug)]
pub struct Ended {
    pub status: ExitStatus,
    pub written: Vec<u8>,
    /// Whether it took longer than its deadline.
    pub is_late: bool,
}

impl Ended {
    /// Whether the system ended it, as when it is short of memory: the file is not to blame.
    /// So does a caller that stopped waiting.
    pub fn was_killed(&self) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt as _;
            const KILL: i32 = 9;
            !self.is_late && self.status.signal() == Some(KILL)
        }
        #[cfg(not(unix))]
        false
    }
}

impl Reader<'_> {
    /// Has `file` read. `is_stopped` waits for the time it is given, or less if nobody needs the
    /// answer any more, which it then says: the process is ended.
    pub fn read(
        self,
        file: File,
        mut is_stopped: impl FnMut(Duration) -> bool,
    ) -> io::Result<Ended> {
        let mut process = Command::new(self.program)
            .arg(self.task)
            .stdin(file)
            .stdout(Stdio::piped())
            .spawn()?;
        let output = process.stdout.take();
        thread::scope(|scope| {
            let written = scope.spawn(move || {
                let mut written = Vec::new();
                if let Some(output) = output {
                    output.take(self.most).read_to_end(&mut written)?;
                }
                Ok::<_, io::Error>(written)
            });
            let started = Instant::now();
            let mut is_late = false;
            let status = loop {
                if let Some(status) = process.try_wait()? {
                    break status;
                }
                let is_stopped = is_stopped(POLL);
                is_late = started.elapsed() > self.deadline;
                if is_stopped || is_late {
                    process.kill()?;
                    break process.wait()?;
                }
            };
            let written = written.join().unwrap_or_else(|_| Ok(Vec::new()))?;
            Ok(Ended {
                status,
                written,
                is_late,
            })
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn read(program: &str, task: &str, deadline: Duration, stop: bool) -> io::Result<Ended> {
        let reader = Reader {
            program: Path::new(program),
            task,
            most: 10,
            deadline,
        };
        reader.read(tempfile::tempfile()?, |time| {
            thread::sleep(time);
            stop
        })
    }

    #[test]
    fn a_process_ends_when_nobody_waits_for_it_or_after_its_deadline() -> io::Result<()> {
        let long = Duration::from_secs(60);
        let started = Instant::now();
        let stopped = read("sleep", "60", long, true)?;
        assert!(stopped.was_killed() && !stopped.is_late);
        let late = read("sleep", "60", POLL, false)?;
        assert!(late.is_late && !late.was_killed());
        assert!(!late.status.success());
        assert!(started.elapsed() < long);
        Ok(())
    }

    #[test]
    fn a_process_that_writes_too_much_is_cut() -> io::Result<()> {
        let ended = read("yes", "read", Duration::from_secs(60), false)?;
        assert!(!ended.status.success());
        assert_eq!(ended.written, b"read\nread\n");
        let ended = read("echo", "read", Duration::from_secs(60), false)?;
        assert!(ended.status.success());
        assert_eq!(ended.written, b"read\n");
        Ok(())
    }
}
