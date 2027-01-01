//! The program that plays, while it runs.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs::File, thread};

use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::wire::Wire;

/// The name of the program, which is beside the application.
pub const PROGRAM: &str = "bathynomos-player-mpv";
/// What it is started for, its first argument.
pub const SOUND: &str = "sound";
/// The path of the render node of the chip that draws may follow.
pub const FILM: &str = "film";

/// Ends the program once it is dropped.
pub struct Process {
    wire: Arc<Wire>,
    ending: Arc<Ending>,
}

#[derive(Default)]
struct Ending {
    /// It is not a failure.
    is_wanted: AtomicBool,
    has_come: AtomicBool,
}

impl Process {
    /// Calls `take` with what the program reports and the files that come with it, from
    /// another thread; with `None` if it ends by itself.
    pub fn start<R: for<'a> Deserialize<'a>>(
        program: &Path,
        task: &[&str],
        mut take: impl FnMut(Option<(R, Vec<File>)>) + Send + 'static,
    ) -> io::Result<Self> {
        let (wire, other) = Wire::pair()?;
        let child = Command::new(program)
            .args(task)
            .stdin(Stdio::from(OwnedFd::from(other)))
            .stdout(Stdio::null())
            .spawn()?;
        let process = Self {
            wire: Arc::new(wire),
            ending: Arc::default(),
        };
        let (wire, ending) = (Arc::clone(&process.wire), Arc::clone(&process.ending));
        thread::Builder::new()
            .name("player".into())
            .spawn(move || follow(&wire, child, &ending, &mut take))?;
        Ok(process)
    }

    pub fn has_ended(&self) -> bool {
        self.ending.has_come.load(Ordering::Relaxed)
    }

    /// Where the orders go, for what gives some from another thread.
    pub fn wire(&self) -> &Arc<Wire> {
        &self.wire
    }

    /// One that is gone says so by itself.
    pub fn order(&self, order: &impl Serialize, files: &[impl AsFd]) -> io::Result<()> {
        match self.wire.send(order, files) {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            sent => sent,
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.ending.is_wanted.store(true, Ordering::Relaxed);
        // One that is gone has closed it.
        let _ = self.wire.close();
    }
}

fn follow<R: for<'a> Deserialize<'a>>(
    wire: &Wire,
    mut child: Child,
    ending: &Ending,
    take: &mut dyn FnMut(Option<(R, Vec<File>)>),
) {
    loop {
        match wire.receive() {
            Ok(Some(told)) => take(Some(told)),
            Ok(None) => break,
            Err(error) => {
                error!(%error, "the player is not understood");
                break;
            }
        }
    }
    ending.has_come.store(true, Ordering::Relaxed);
    // It plays nothing that it can tell any more. One that has ended cannot be ended.
    let _ = child.kill();
    match child.wait() {
        Ok(status) if !ending.is_wanted.load(Ordering::Relaxed) => {
            error!(%status, "the player ended by itself");
            take(None);
        }
        Ok(_) => {}
        Err(error) => warn!(%error, "the end of the player is not known"),
    }
}
