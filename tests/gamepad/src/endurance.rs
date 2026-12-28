//! Hours of what a player does, in rounds that all start and end on home with nothing open, so
//! that what the console uses can be compared from one to the next.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use hearth_test_endurance::SAMPLES;

use crate::drive::{Driver, RESULTS_DIR};
use crate::recording::Recording;
use crate::usage;

/// The games of the USB drive.
const GAMES: usize = 5;

/// The game of each round during which the console sleeps.
const SLEEPS_IN: usize = 0;

/// How long the console took to answer the presses of a round, by what they asked for.
#[derive(Default)]
struct Answers(BTreeMap<String, u64>);

impl Answers {
    /// Counts what `driver` waited for since the last time as `what`.
    fn count(&mut self, what: &str, driver: &mut Driver) {
        let time = driver.take_answer_time().as_millis() as u64;
        *self.0.entry(what.to_owned()).or_default() += time;
    }
}

/// Plays rounds for `length`, on a console that has the games and the app. A round leaves the app
/// first on home, where the next one finds it, in this boot or another.
pub fn play(driver: &mut Driver, recording: &Recording, length: Duration) -> Result<()> {
    let end = Instant::now() + length;
    let mut rounds = 0;
    while Instant::now() < end {
        let answers = play_round(driver, recording)?;
        let sample = serde_json::to_string(&usage::measure(answers.0)?)?;
        write_line(&sample)?;
        for wait in 0..3 {
            std::process::Command::new("/usr/bin/sh").arg("-c").arg(format!(
                "for p in /proc/[0-9]*; do read -r c < $p/comm; case $c in hearth-shell) cat $p/smaps > /run/hearthvm/smaps-{rounds}-{wait};; esac; done"
            )).status()?;
            std::thread::sleep(Duration::from_secs(10));
        }
        rounds += 1;
        println!("round {rounds} played");
    }
    Ok(())
}

fn play_round(driver: &mut Driver, recording: &Recording) -> Result<Answers> {
    let mut answers = Answers::default();
    driver.take_answer_time();
    driver.launch_first_app()?;
    use_program(driver, recording, &mut answers, false)?;
    for game in 0..GAMES {
        // The one played the longest ago is the last on home.
        driver.launch_emulated_game_after(GAMES)?;
        use_program(driver, recording, &mut answers, game == SLEEPS_IN)?;
    }
    // The app is now the last.
    driver.focus_after(GAMES)?;
    driver.remove_program()?;
    answers.count("remove", driver);
    driver.install_app_again()?;
    answers.count("install", driver);
    driver.sleep_on_home()?;
    answers.count("sleep", driver);
    driver.leave_alone()?;
    Ok(answers)
}

/// Plays the program that has just been launched, leaves it for home and comes back, and closes it.
fn use_program(
    driver: &mut Driver,
    recording: &Recording,
    answers: &mut Answers,
    sleeps: bool,
) -> Result<()> {
    answers.count("start", driver);
    driver.replay(recording)?;
    driver.round_trip()?;
    answers.count("home and back", driver);
    if sleeps {
        driver.sleep_during_play()?;
        answers.count("sleep", driver);
    }
    driver.close_game()?;
    answers.count("close", driver);
    Ok(())
}

fn write_line(sample: &str) -> Result<()> {
    let path = Path::new(RESULTS_DIR).join(SAMPLES);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    writeln!(file, "{sample}").with_context(|| format!("writing {}", path.display()))
}
