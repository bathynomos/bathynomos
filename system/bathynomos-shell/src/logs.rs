//! Has the program that faces the phone offer the logs, for as long as the stage
//! "Problem report" shows ([ADR 0112](../../../docs/adr/0112-the-logs-by-a-phone.md)). The
//! shell itself opens nothing on the network.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::pin::pin;
use std::time::Duration;

use async_channel::Receiver;
use async_io::{Async, Timer};
use bathynomos_logs::{Opened, Request, SOCKET, UNIT};
use bathynomos_system::{bus, system_units};
use futures_lite::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use futures_util::future::{self, Either};
use tracing::{info, warn};

/// How long the file may take to be ready, with the longest journal on the slowest machine.
const PREPARING: Duration = Duration::from_secs(120);

/// How long the program has to end, which systemd kills well before.
const STOPPING: Duration = Duration::from_secs(20);

/// The longest answer of the program, which is an address.
const MAX_ANSWER: u64 = 4096;

/// One offer of the logs, among those of this session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct OfferId(u32);

impl OfferId {
    #[must_use]
    pub(crate) fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Takes the place of the offer before.
    Offer(OfferId, Request),
    Withdraw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub offer: OfferId,
    pub news: News,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum News {
    /// A phone can open the page at this address.
    Ready(String),
    /// Nothing is there any more, or never was.
    Ended,
}

/// Follows `commands` until their channel closes.
pub async fn serve(commands: Receiver<Command>, report: impl Fn(Report)) {
    serve_through(Path::new(SOCKET), stop, commands, report).await;
}

async fn serve_through(
    socket: &Path,
    stop: impl AsyncFn(),
    commands: Receiver<Command>,
    report: impl Fn(Report),
) {
    let mut next = None;
    while let Some(command) = match next.take() {
        Some(command) => Some(command),
        None => commands.recv().await.ok(),
    } {
        let Command::Offer(offer, request) = command else {
            continue;
        };
        {
            let ready = |address| {
                info!("the logs are offered");
                report(Report {
                    offer,
                    news: News::Ready(address),
                });
            };
            let offered = pin!(offer_logs(socket, &request, ready));
            match future::select(offered, pin!(commands.recv())).await {
                Either::Left((ended, _)) => {
                    match ended {
                        Ok(()) => info!("the logs are no longer offered"),
                        Err(error) => warn!(%error, "the logs cannot be offered"),
                    }
                    report(Report {
                        offer,
                        news: News::Ended,
                    });
                }
                Either::Right((command, _)) => next = command.ok(),
            }
        }
        // It ends with its link, which is closed by now.
        stop().await;
    }
}

/// Has the program offer the logs until it ends.
async fn offer_logs(
    socket: &Path,
    request: &Request,
    ready: impl FnOnce(String),
) -> io::Result<()> {
    let mut link = Async::<UnixStream>::connect(socket).await?;
    link.write_all(&request.to_line()?).await?;
    let mut link = BufReader::new(link).take(MAX_ANSWER);
    let mut answer = Vec::new();
    let answered = pin!(link.read_until(b'\n', &mut answer));
    match future::select(answered, Timer::after(PREPARING)).await {
        Either::Left((read, _)) => read?,
        Either::Right(_) => return Err(io::ErrorKind::TimedOut.into()),
    };
    if answer.is_empty() {
        return Err(io::Error::other(
            "the program ended, and its journal says why",
        ));
    }
    let opened: Opened = serde_json::from_slice(&answer)?;
    ready(opened.address);
    // It says nothing more.
    link.read(&mut [0]).await?;
    Ok(())
}

async fn stop() {
    let stopping = bus::within(STOPPING, async {
        Ok(system_units::stop(&bus::system().await?, UNIT).await)
    });
    if let Err(error) = stopping.await.map_err(system_units::Error::from).flatten() {
        warn!(%error, "cannot tell whether the program that offers the logs has ended");
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::io::{BufRead as _, Read as _, Write as _};
    use std::os::unix::net::UnixListener;
    use std::thread;

    use async_io::block_on;
    use bathynomos_logs::Words;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const ADDRESS: &str = "http://192.168.1.20:4000/word/";

    fn request() -> Request {
        Request {
            words: Words::default(),
            names: vec!["Zoe".to_owned()],
        }
    }

    #[test]
    fn the_program_is_reached_told_then_left() -> TestResult {
        let directory = tempfile::tempdir()?;
        let socket = directory.path().join("logs");
        let listener = UnixListener::bind(&socket)?;
        let program = thread::spawn(move || -> io::Result<Request> {
            let (mut link, _) = listener.accept()?;
            let mut line = String::new();
            io::BufReader::new(&link).read_line(&mut line)?;
            let opened = Opened {
                address: ADDRESS.to_owned(),
            };
            link.write_all(&serde_json::to_vec(&opened)?)?;
            link.write_all(b"\n")?;
            // Until the shell leaves.
            link.read_to_end(&mut Vec::new())?;
            Ok(serde_json::from_str(&line)?)
        });
        let (sender, commands) = async_channel::unbounded();
        let offer = OfferId::default().next();
        sender.try_send(Command::Offer(offer, request()))?;
        let reports = RefCell::new(Vec::new());
        let stops = Cell::new(0);
        let withdraw = RefCell::new(Some(sender));
        block_on(serve_through(
            &socket,
            async || stops.set(stops.get() + 1),
            commands,
            |report| {
                reports.borrow_mut().push(report);
                if let Some(sender) = withdraw.borrow_mut().take() {
                    let _ = sender.try_send(Command::Withdraw);
                }
            },
        ));
        let told = program.join().map_err(|_| "the program panicked")??;
        assert_eq!(told, request());
        let news = News::Ready(ADDRESS.to_owned());
        assert_eq!(*reports.borrow(), [Report { offer, news }]);
        assert_eq!(stops.get(), 1);
        Ok(())
    }

    #[test]
    fn a_program_that_ends_is_told() -> TestResult {
        let directory = tempfile::tempdir()?;
        let socket = directory.path().join("logs");
        let listener = UnixListener::bind(&socket)?;
        let program = thread::spawn(move || listener.accept().map(drop));
        let (sender, commands) = async_channel::unbounded();
        let offer = OfferId::default().next();
        sender.try_send(Command::Offer(offer, request()))?;
        let reports = RefCell::new(Vec::new());
        let report = |report| {
            reports.borrow_mut().push(report);
            sender.close();
        };
        block_on(serve_through(&socket, async || (), commands, report));
        program.join().map_err(|_| "the program panicked")??;
        let news = News::Ended;
        assert_eq!(*reports.borrow(), [Report { offer, news }]);
        Ok(())
    }
}
