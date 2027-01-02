//! Has a program of its own play what the playback asks, and starts another when that one
//! fails.

use std::convert::Infallible;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::error;

use crate::playback::{Order, Report};
use crate::process::{Process, SOUND};

/// What opens the file of a song.
type Opener<T> = Box<dyn Fn(T) -> io::Result<File> + Send>;

/// The program only runs while something is to be heard.
pub struct Player<T> {
    program: PathBuf,
    open: Opener<T>,
    report: Arc<dyn Fn(Report) + Send + Sync>,
    running: Option<Process>,
    speed: f64,
    loudness: f64,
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
        if opens && self.running.as_ref().is_none_or(Process::has_ended) {
            let report = Arc::clone(&self.report);
            let running = Process::start(&self.program, &[SOUND], move |told| {
                report(told.map_or(Report::Gone, |(told, _)| told));
            })?;
            pass(&running, Order::Speed(self.speed))?;
            pass(&running, Order::Loudness(self.loudness))?;
            self.running = Some(running);
        }
        match &self.running {
            Some(running) => pass(running, order),
            // It is about what plays, and nothing does.
            None => Ok(()),
        }
    }
}

/// The program gets the order, and the file of its song apart.
fn pass(running: &Process, order: Order<File>) -> io::Result<()> {
    let mut file = None;
    let Ok(order) = order.try_map(|it| {
        file = Some(it);
        Ok::<_, Infallible>(())
    });
    running.order(&order, file.as_slice())
}
