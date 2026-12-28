//! What the shell does when only the router is silent, then when a Wi-Fi connection that is up
//! loses all it receives. No client of ours runs meanwhile: NetworkManager's own tool, and the
//! kernel, tell what became of the connection.

use std::fs;
use std::io;
use std::net::UdpSocket;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use async_io::Timer;

use crate::network::{output, wait_until};
use crate::time_server;

/// The network of both `hostapd.conf` and `hostapd-5ghz.conf`.
pub const TWO_BANDS: &str = "BathynomOS two bands";
/// What the air does next is read from this file (`xtask/src/vm/guest.rs`).
const AIR: &str = "/run/bathynomos/vm-air";
const IW: &str = "/run/payload/radios/iw";
const ROUTER: &str = "10.90.0.1";
const EVERYBODY: &str = "10.90.0.255:9";

const REPAIR_TIMEOUT: Duration = Duration::from_secs(90);
/// The kernel notices a silent router in less, as `guest.rs` sets it.
const LONG_ENOUGH: Duration = Duration::from_secs(30);

/// Starts on [`TWO_BANDS`], at 5 GHz.
pub async fn check() -> Result<()> {
    let first = connection()?;
    expect_band("starts-at-5-ghz", "5180")?;
    let question = Question::new()?;
    question.wait_answer("router-answers").await?;

    // Before any repair, which would count for the next.
    let game = Game::start()?;
    air("router-off")?;
    question.wait_silence("router-off").await?;
    let start = Instant::now();
    while start.elapsed() < LONG_ENOUGH {
        question.ask();
        Timer::after(Duration::from_millis(200)).await;
        if connection()? != first {
            bail!("a router that is off made the console connect again");
        }
    }
    if question.is_answered()? {
        bail!("the router was not off");
    }
    drop(game);
    println!("check=silent-router-left-alone");
    air("router-on")?;
    question.wait_answer("router-answers-again").await?;

    air("lose")?;
    let second = question.wait_repair("connected-again", &first).await?;
    expect_band("still-at-5-ghz", "5180")?;

    air("lose")?;
    question.wait_repair("connected-once-more", &second).await?;
    expect_band("now-at-2-4-ghz", "2412")?;
    let show = "--get-values 802-11-wireless.band connection show id";
    wait_until("band-free", || {
        output("nmcli", show.split(' ').chain([TWO_BANDS])).is_ok_and(|band| band.is_empty())
    })
    .await
}

/// Has the access points carry out a request, which is there whole or not at all.
fn air(request: &str) -> Result<()> {
    let written = format!("{AIR}.new");
    fs::write(&written, request).context(AIR)?;
    fs::rename(&written, AIR).context(AIR)
}

/// The Wi-Fi connection, which has a new name each time it is made.
fn connection() -> Result<String> {
    let show = "--get-values GENERAL.CON-PATH device show wlan0";
    output("nmcli", show.split(' '))
}

fn expect_band(what: &str, frequency: &str) -> Result<()> {
    let link = output(IW, "dev wlan0 link".split(' '))?;
    let found = link
        .lines()
        .find_map(|line| line.trim().strip_prefix("freq: "))
        .with_context(|| format!("{what}: {link}"))?;
    if found.split('.').next() != Some(frequency) {
        bail!("{what}: at {found} MHz");
    }
    println!("check={what}");
    Ok(())
}

/// A game that looks for others: it sends to everybody until it is dropped, and the access point
/// sends it all back, for the console to drop.
struct Game {
    _running: Sender<()>,
}

impl Game {
    fn start() -> Result<Game> {
        let everybody = UdpSocket::bind("0.0.0.0:0")?;
        everybody.set_broadcast(true)?;
        let (running, ended) = mpsc::channel();
        thread::spawn(move || {
            let every = Duration::from_millis(20);
            while ended.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                let _ = everybody.send_to(b"anyone?", EVERYBODY);
            }
        });
        Ok(Game { _running: running })
    }
}

/// Questions to the time server of the router, over and over: a console that asks nothing
/// has nothing to lose.
struct Question(UdpSocket);

impl Question {
    fn new() -> Result<Question> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.set_nonblocking(true)?;
        Ok(Question(socket))
    }

    /// The network may be gone for the time of a repair.
    fn ask(&self) {
        let _ = self.0.send_to(&[0; time_server::SIZE], (ROUTER, 123));
    }

    /// Whether an answer came since the last call.
    fn is_answered(&self) -> Result<bool> {
        let mut answered = false;
        loop {
            match self.0.recv(&mut [0; time_server::SIZE]) {
                Ok(_) => answered = true,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(answered),
                Err(error) => return Err(error.into()),
            }
        }
    }

    async fn wait_answer(&self, what: &str) -> Result<()> {
        let deadline = Instant::now() + REPAIR_TIMEOUT;
        while !self.is_answered()? {
            if Instant::now() > deadline {
                bail!("{what}: nothing after {REPAIR_TIMEOUT:?}");
            }
            self.ask();
            Timer::after(Duration::from_millis(200)).await;
        }
        println!("check={what}");
        Ok(())
    }

    /// Waits until the router has answered nothing for a while.
    async fn wait_silence(&self, what: &str) -> Result<()> {
        let start = Instant::now();
        loop {
            for _ in 0..10 {
                self.ask();
                Timer::after(Duration::from_millis(200)).await;
            }
            if !self.is_answered()? {
                break;
            }
            if start.elapsed() > REPAIR_TIMEOUT {
                bail!("{what}: still answers after {REPAIR_TIMEOUT:?}");
            }
        }
        println!("check={what}");
        Ok(())
    }

    /// Waits until the router answers through another connection than `before`; gives it.
    async fn wait_repair(&self, what: &str, before: &str) -> Result<String> {
        let start = Instant::now();
        loop {
            self.ask();
            Timer::after(Duration::from_millis(200)).await;
            let now = connection()?;
            if !now.is_empty() && now != before {
                break;
            }
            if start.elapsed() > REPAIR_TIMEOUT {
                bail!("{what}: the same connection after {REPAIR_TIMEOUT:?}");
            }
        }
        // Answers of the connection before may still wait.
        self.is_answered()?;
        self.wait_answer(what).await?;
        println!("repaired in {:.1?}", start.elapsed());
        connection()
    }
}
