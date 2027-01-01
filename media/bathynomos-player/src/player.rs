//! Has a program of its own play what the playback asks, and starts another when that one
//! fails.

use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use tracing::{error, warn};

use crate::playback::{Order, Report};
use crate::wire::Wire;

/// The name of the program, which is beside the application.
pub const PROGRAM: &str = "bathynomos-player-mpv";

/// What opens the file of a song.
type Opener<T> = Box<dyn Fn(T) -> io::Result<File> + Send>;

/// The program only runs while something is to be heard.
pub struct Player<T> {
    program: PathBuf,
    open: Opener<T>,
    report: Arc<dyn Fn(Report) + Send + Sync>,
    running: Option<Running>,
    speed: f64,
    loudness: f64,
}

struct Running {
    wire: Arc<Wire>,
    ending: Arc<Ending>,
}

#[derive(Default)]
struct Ending {
    /// It is not a failure.
    is_wanted: AtomicBool,
    has_come: AtomicBool,
}

impl<T> Player<T> {
    /// Calls `report` with all that happens to the songs, from any thread.
    pub fn new(
        program: &Path,
        open: impl Fn(T) -> io::Result<File> + Send + 'static,
        report: impl Fn(Report) + Send + Sync + 'static,
    ) -> Self {
        Self {
            program: program.to_owned(),
            open: Box::new(open),
            report: Arc::new(report),
            running: None,
            speed: 1.0,
            loudness: 1.0,
        }
    }

    /// Does what the playback asks. It may wait for the drive of a song.
    pub fn obey(&mut self, order: Order<T>) {
        let opens = matches!(order, Order::Open(..));
        let done = match order.try_map(&self.open) {
            Ok(order) => self.pass(order),
            Err(error) => Err(error),
        };
        let Err(error) = done else {
            return;
        };
        error!(%error, "an order is not obeyed");
        // What was to follow is opened again when its time comes.
        if opens {
            self.running = None;
            (self.report)(Report::Gone);
        }
    }

    fn pass(&mut self, order: Order<File>) -> io::Result<()> {
        match order {
            Order::Stop => {
                self.running = None;
                return Ok(());
            }
            Order::Speed(speed) => self.speed = speed,
            Order::Loudness(part) => self.loudness = part,
            _ => {}
        }
        let opens = matches!(order, Order::Open(..));
        if opens && self.running.as_ref().is_none_or(Running::has_ended) {
            let running = Running::start(&self.program, Arc::clone(&self.report))?;
            running.order(Order::Speed(self.speed))?;
            running.order(Order::Loudness(self.loudness))?;
            self.running = Some(running);
        }
        match &self.running {
            Some(running) => running.order(order),
            // It is about what plays, and nothing does.
            None => Ok(()),
        }
    }
}

impl Running {
    fn start(program: &Path, report: Arc<dyn Fn(Report) + Send + Sync>) -> io::Result<Self> {
        let (wire, other) = Wire::pair()?;
        let child = Command::new(program)
            .stdin(Stdio::from(OwnedFd::from(other)))
            .stdout(Stdio::null())
            .spawn()?;
        let wire = Arc::new(wire);
        let running = Self {
            wire: Arc::clone(&wire),
            ending: Arc::default(),
        };
        let ending = Arc::clone(&running.ending);
        thread::Builder::new()
            .name("player".into())
            .spawn(move || follow(&wire, child, &ending, &*report))?;
        Ok(running)
    }

    fn has_ended(&self) -> bool {
        self.ending.has_come.load(Ordering::Relaxed)
    }

    /// One that is gone says so by itself.
    fn order(&self, order: Order<File>) -> io::Result<()> {
        match self.wire.order(order) {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            sent => sent,
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.ending.is_wanted.store(true, Ordering::Relaxed);
        // One that is gone has closed it.
        let _ = self.wire.close();
    }
}

fn follow(wire: &Wire, mut child: Child, ending: &Ending, report: &dyn Fn(Report)) {
    loop {
        match wire.next_report() {
            Ok(Some(told)) => report(told),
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
            report(Report::Gone);
        }
        Ok(_) => {}
        Err(error) => warn!(%error, "the end of the player is not known"),
    }
}
