//! The program plays what an application gives it.

use std::error::Error;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_player::given;
use bathynomos_player::playback::{Order, Playback, Report};
use bathynomos_player::player::Player;
use bathynomos_player::queue::Queue;

const PATIENCE: Duration = Duration::from_secs(20);

/// This many milliseconds of silence.
fn silence(path: &Path, length: u32) -> io::Result<()> {
    const RATE: u32 = 8000;
    let length = length * (RATE / 1000);
    let mut file = b"RIFF".to_vec();
    file.extend((36 + length).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE].map(u32::to_le_bytes).concat());
    file.extend([1_u16, 8].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(length.to_le_bytes());
    file.resize(file.len() + length as usize, 128);
    fs::write(path, file)
}

struct Listener {
    player: Player<PathBuf>,
    playback: Playback<PathBuf>,
    told: Receiver<Report>,
}

impl Listener {
    fn new() -> Self {
        Self::opening(File::open)
    }

    fn opening(open: impl Fn(PathBuf) -> io::Result<File> + Send + 'static) -> Self {
        let (tell, told) = mpsc::channel();
        let program = Path::new(env!("CARGO_BIN_EXE_bathynomos-player-mpv"));
        let player = Player::new(program, open, move |report| {
            // The test may have ended.
            let _ = tell.send(report);
        });
        Self {
            player,
            playback: Playback::default(),
            told,
        }
    }

    fn obey(&mut self, orders: Vec<Order<PathBuf>>) {
        orders.into_iter().for_each(|it| self.player.obey(it));
    }

    /// Goes on until this holds of the playback.
    fn until(
        &mut self,
        is_there: impl Fn(&Playback<PathBuf>) -> bool,
    ) -> Result<(), Box<dyn Error>> {
        while !is_there(&self.playback) {
            let report = self.told.recv_timeout(PATIENCE)?;
            let orders = self.playback.take(report);
            self.obey(orders);
        }
        Ok(())
    }
}

#[test]
fn songs_follow_each_other_past_those_that_do_not_play() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let paths = ["one", "damaged", "missing", "last"].map(|it| directory.path().join(it));
    silence(&paths[0], 30_000)?;
    fs::write(&paths[1], "no sound")?;
    silence(&paths[3], 1_000)?;
    let mut listener = Listener::new();
    let orders = listener.playback.play(Queue::new(paths.to_vec(), 0));
    listener.obey(orders);
    listener.until(|playback| playback.position() > 0.5)?;
    assert_eq!(listener.playback.queue().place(), 0);

    let orders = listener.playback.seek(29.0);
    listener.obey(orders);
    listener.until(|playback| playback.queue().place() == 3)?;
    listener.until(Playback::is_over)
}

#[test]
fn a_song_that_starts_keeps_its_file() -> Result<(), Box<dyn Error>> {
    const SONGS: usize = 40;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("short");
    silence(&path, 100)?;
    let mut listener = Listener::new();
    let songs = vec![path; SONGS];
    let orders = listener.playback.play(Queue::new(songs, 0));
    listener.obey(orders);
    while !listener.playback.is_over() {
        let report = listener.told.recv_timeout(PATIENCE)?;
        assert!(!matches!(report, Report::Failed(_)), "{report:?}");
        let orders = listener.playback.take(report);
        listener.obey(orders);
    }
    assert_eq!(listener.playback.queue().place(), SONGS - 1);
    Ok(())
}

#[test]
fn a_pause_and_a_speed_are_obeyed() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("book");
    silence(&path, 60_000)?;
    let mut listener = Listener::new();
    listener.player.obey(Order::Speed(2.0));
    let orders = listener.playback.play_from(Queue::new(vec![path], 0), 20.0);
    listener.obey(orders);
    listener.until(|playback| playback.position() > 20.1)?;
    let (since, from) = (Instant::now(), listener.playback.position());
    listener.until(|playback| playback.position() > from + 3.0)?;
    let speed = (listener.playback.position() - from) / since.elapsed().as_secs_f64();
    assert!((1.5..2.6).contains(&speed), "{speed}");

    let orders = listener.playback.toggle();
    listener.obey(orders);
    thread::sleep(Duration::from_secs(1));
    // What was told before the pause was obeyed.
    let told = listener.told.try_iter().count();
    assert!(told < 3, "{told} reports");
    Ok(())
}

#[test]
fn what_the_application_fetches_plays_as_a_file_does() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("far");
    silence(&path, 600_000)?;
    let mut listener = Listener::opening(|path| given::give(File::open(path)?));
    let orders = listener.playback.play_from(Queue::new(vec![path], 0), 20.0);
    listener.obey(orders);
    listener.until(|playback| playback.position() > 20.1)?;
    let orders = listener.playback.seek(599.0);
    listener.obey(orders);
    listener.until(Playback::is_over)
}
