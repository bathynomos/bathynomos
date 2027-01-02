//! A game played through the library, as the engine does.

use std::io;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver as Inbox, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use bathynomos_decoder::{Decoder, Picture, Planes};
use bathynomos_gamestream::Error;
use bathynomos_gamestream::computer::Computer as Kept;
use bathynomos_gamestream::host::Host;
use bathynomos_gamestream::interruption::Interruption;
use bathynomos_gamestream::library::Library;
use bathynomos_gamestream::stream::{
    Codec, Controller, ControllerState, End, Family, Opening, Receiver, Settings, Stream, button,
};

use bathynomos_test_sunshine::Computer;

use crate::Paired;

const TIMEOUT: Duration = Duration::from_secs(10);
const PICTURES: usize = 30;
/// Where Sunshine takes the requests for streams, from its first port on.
const RTSP: u16 = 21;
/// Another address of this machine.
const ELSEWHERE: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
/// What the computer's screen shows, and the same in the colours of the stream (BT.709, in
/// the narrow range).
const COLOUR: &str = "#c03020";
const SAMPLES: [u8; 3] = [83, 106, 192];

/// Held by a test that plays: the library has a single stream at a time.
static PLAYING: Mutex<()> = Mutex::new(());

enum Event {
    Start(Codec, u16, u16),
    Picture { data: Vec<u8>, whole: bool },
    End(End),
}

struct Console(Sender<Event>);

impl Console {
    fn tell(&self, event: Event) {
        // The test may have seen enough.
        let _ = self.0.send(event);
    }
}

impl Receiver for Console {
    fn start(&self, codec: Codec, width: u16, height: u16) {
        self.tell(Event::Start(codec, width, height));
    }

    fn picture(&self, data: Vec<u8>, whole: bool) -> bool {
        self.tell(Event::Picture { data, whole });
        true
    }

    fn sound(&self, _packet: Option<&[u8]>) {}

    fn vibrate(&self, _controller: u8, _low: u16, _high: u16) {}

    fn quality(&self, _good: bool) {}

    fn end(&self, end: End) {
        self.tell(Event::End(end));
    }
}

fn play(
    library: &Arc<Library>,
    host: &Host<'_>,
    game: u32,
    opening: Opening,
) -> Result<(Stream, Inbox<Event>)> {
    let settings = Settings {
        width: 1280,
        height: 720,
        rate: 60,
        bit_rate: 10_000,
        codecs: vec![Codec::H264, Codec::Hevc, Codec::Av1],
        slices: 4,
    };
    let (sender, events) = mpsc::channel();
    let console = Arc::new(Console(sender));
    let stream = Stream::open(Arc::clone(library), host, game, opening, &settings, console)?;
    Ok((stream, events))
}

fn libraries() -> Result<PathBuf> {
    let directory =
        std::env::var_os("BATHYNOMOS_LIBRARIES_DIR").context("BATHYNOMOS_LIBRARIES_DIR")?;
    Ok(directory.into())
}

/// Checks that a picture is of the size asked for, and of [`COLOUR`] where the pointer is not.
fn check(picture: &Picture) -> Result<()> {
    ensure!(picture.size() == (1280, 720), "{:?}", picture.size());
    let Planes::Memory([y, u, v]) = picture.planes()? else {
        bail!("no GPU decodes here");
    };
    let samples = [
        y.samples[180 * y.pitch + 320],
        u.samples[90 * u.pitch + 160],
        v.samples[90 * v.pitch + 160],
    ];
    let close = samples
        .iter()
        .zip(SAMPLES)
        .all(|(&is, was)| is.abs_diff(was) <= 3);
    ensure!(close, "the samples are {samples:?}");
    Ok(())
}

/// Decodes until enough pictures came, the first one whole.
fn watch(events: &Inbox<Event>) -> Result<()> {
    let start = events.recv_timeout(TIMEOUT)?;
    ensure!(
        matches!(start, Event::Start(Codec::H264, 1280, 720)),
        "the software encoder makes H.264"
    );
    let library = bathynomos_decoder::Library::load(&libraries()?.join("libavcodec.so"))?;
    let library = Arc::new(library);
    let new_decoder = || Decoder::new(&library, bathynomos_decoder::Codec::H264, None);
    let mut decoder = new_decoder()?;
    let mut last = None;
    for number in 0..PICTURES {
        match events.recv_timeout(TIMEOUT)? {
            Event::Picture { data, whole } => {
                ensure!(number > 0 || whole, "the first picture is not whole");
                last = Some(decoder.decode(&data)?);
                let alone = new_decoder()?.decode(&data);
                ensure!(
                    alone.is_ok() == whole,
                    "drawn from pictures that it never had"
                );
            }
            Event::Start(..) => bail!("started twice"),
            Event::End(end) => bail!("ended: {end:?}"),
        }
    }
    // The first ones are black when they are sent before the screen is read.
    check(&last.context("no picture")?)
}

fn number_of(host: &Host<'_>, title: &str) -> Result<u32> {
    let games = host.games()?;
    let game = games.iter().find(|game| game.title == title);
    Ok(game.context("not listed")?.number)
}

#[test]
fn a_game_is_played_left_found_again_and_ends_by_itself() -> Result<()> {
    let _playing = PLAYING.lock().unwrap_or_else(PoisonError::into_inner);
    let computer = Computer::start("Player", 25_000)?;
    let paired = Paired::new(&computer)?;
    computer.paint(COLOUR)?;
    let library = Library::load(&libraries()?.join("libmoonlight-common-c.so"))?;
    let library = Arc::new(library);
    let kept = Kept::load(paired.0.path())?;
    let host = Host::new(&library, &kept)?;
    let tower = number_of(&host, "Tower & Sons")?;

    let absent = play(&library, &host, tower, Opening::Return).err();
    let absent = absent.context("a game that nothing opened")?.downcast()?;
    assert!(matches!(absent, Error::NothingOpen));

    let (mut stream, events) = play(&library, &host, tower, Opening::Start)?;
    stream.connect(0, Controller::new(Family::Xbox, true));
    let state = ControllerState {
        buttons: button::SOUTH,
        ..ControllerState::default()
    };
    stream.send(0, state);
    watch(&events)?;
    drop(stream);
    assert_eq!(host.info()?.open, Some(tower), "leaving closed the game");

    let (stream, events) = play(&library, &host, tower, Opening::Return)?;
    watch(&events)?;
    drop(stream);

    let short = number_of(&host, "Short")?;
    let refused = play(&library, &host, short, Opening::Start).err();
    let refused = refused.context("two games are open")?;
    let refused = refused.downcast::<Error>()?;
    assert!(matches!(refused, Error::OtherGame(open) if open == tower));
    host.close(tower)?;

    let (_stream, events) = play(&library, &host, short, Opening::Start)?;
    watch(&events)?;
    loop {
        match events.recv_timeout(TIMEOUT)? {
            Event::Picture { .. } => {}
            Event::Start(..) => bail!("started twice"),
            Event::End(end) => {
                assert_eq!(end, End::Closed);
                break;
            }
        }
    }
    assert_eq!(host.info()?.open, None);
    Ok(())
}

/// Carries to `address` all that comes to the same port of [`ELSEWHERE`].
fn relay(address: SocketAddr) -> Result<SocketAddr> {
    let relay = TcpListener::bind((ELSEWHERE, address.port()))?;
    let relayed = relay.local_addr()?;
    thread::spawn(move || -> io::Result<()> {
        loop {
            let (near, _) = relay.accept()?;
            let far = TcpStream::connect(address)?;
            for (mut from, mut to) in [(near.try_clone()?, far.try_clone()?), (far, near)] {
                thread::spawn(move || {
                    let _ = io::copy(&mut from, &mut to);
                    let _ = to.shutdown(Shutdown::Write);
                });
            }
        }
    });
    Ok(relayed)
}

#[test]
fn an_opening_is_given_up_when_the_computer_falls_silent() -> Result<()> {
    let _playing = PLAYING.lock().unwrap_or_else(PoisonError::into_inner);
    let computer = Computer::start_at_one_address("Mute", 26_000)?;
    let paired = Paired::new(&computer)?;
    let library = Arc::new(Library::load(
        &libraries()?.join("libmoonlight-common-c.so"),
    )?);
    let mut kept = Kept::load(paired.0.path())?;
    // It answers what it is asked over HTTPS, and then nothing where the stream is asked for.
    let silent = TcpListener::bind((ELSEWHERE, 26_000 + RTSP))?;
    kept.address = relay(kept.address)?;
    let interruption = Interruption::default();
    let host = Host::new(&library, &kept)?.until(interruption.clone());
    let tower = number_of(&host, "Tower & Sons")?;

    let (failure, waited) = thread::scope(|scope| -> Result<_> {
        let opening = scope.spawn(|| play(&library, &host, tower, Opening::Start).err());
        let _connection = silent.accept()?;
        thread::sleep(Duration::from_millis(500));
        let start = Instant::now();
        interruption.ask();
        let failure = opening.join().ok().context("the opening panicked")?;
        Ok((failure, start.elapsed()))
    })?;
    let failure = failure.context("it opened")?.downcast::<Error>()?;
    assert!(matches!(failure, Error::Interrupted), "{failure}");
    ensure!(waited < Duration::from_secs(1), "took {waited:?}");
    Ok(())
}
