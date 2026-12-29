//! The bit rate: an estimate for the picture at first, then what the network carried the last
//! times that the game was played, by the rules for the level of a game
//! ([ADR 0048](../../../docs/adr/0048-what-a-machine-can-run.md)).

use std::path::Path;
use std::time::{Duration, Instant};

use bathynomos_engine::levels::{Machine, Memory, Play, Scale, Stretch};

/// Bits for a pixel that make a picture without visible faults. Chosen, not measured: about
/// 20 megabits a second for 1920x1080 at 60 pictures.
const PIXEL: f64 = 0.16;
/// The rates that the memory chooses from, in hundredths of the estimate.
const SCALES: [Scale; 7] = [25, 35, 50, 70, 100, 140, 200];
const ESTIMATE: Scale = 100;
/// Time after which the network is judged.
const STRETCH: Duration = Duration::from_secs(15);

/// A picture, and how many come in a second.
#[derive(Clone, Copy, Debug)]
pub struct Pictures {
    pub size: (u16, u16),
    pub rate: u16,
}

pub struct BitRate {
    memory: Memory,
    play: Play,
    /// Since when the network is watched, while there is a link.
    since: Option<Instant>,
    /// It lost some of what was sent in this stretch.
    lost: bool,
    /// It loses some now.
    losing: bool,
}

impl BitRate {
    /// That of `game`, from what the engine's `cache` remembers of the network of `computer`.
    pub fn open(cache: Option<&Path>, computer: String, size: (u16, u16), game: String) -> Self {
        let machine = Machine {
            system: "remote".to_owned(),
            gpu: computer,
            build: env!("CARGO_PKG_VERSION").to_owned(),
            pictures: vec![(size.0.into(), size.1.into())],
        };
        let mut memory = Memory::open(cache, machine, game);
        let play = memory.start(&SCALES, ESTIMATE);
        memory.keep_in_play(&play);
        Self {
            memory,
            play,
            since: None,
            lost: false,
            losing: false,
        }
    }

    /// In kilobits a second.
    pub fn of(&self, pictures: Pictures) -> u32 {
        let pixels = f64::from(pictures.size.0) * f64::from(pictures.size.1);
        let estimate = pixels * f64::from(pictures.rate) * PIXEL / 1000.0;
        (estimate * f64::from(self.play.scale()) / f64::from(ESTIMATE)) as u32
    }

    /// A link shows the game.
    pub fn link_opened(&mut self, now: Instant) {
        self.since = Some(now);
        self.lost = false;
        self.losing = false;
    }

    /// What breaks a link tells nothing of the rate.
    pub fn link_ended(&mut self) {
        self.since = None;
    }

    pub fn quality(&mut self, good: bool) {
        self.losing = !good;
        self.lost |= self.losing;
    }

    /// To be called more often than a stretch lasts.
    pub fn watch(&mut self, now: Instant) {
        if self.since.is_none_or(|since| now - since < STRETCH) {
            return;
        }
        let stretch = if self.lost {
            Stretch::GpuLate
        } else {
            // That it carries this rate does not say that it would carry more.
            Stretch::Steady
        };
        self.since = Some(now);
        self.lost = self.losing;
        if self.play.went(stretch) {
            self.memory.keep_in_play(&self.play);
        }
    }

    /// The player leaves the game, for a while or for good.
    pub fn left(&mut self) {
        self.link_ended();
        self.play.ended();
        self.memory.keep_in_play(&self.play);
    }

    /// The player is back: the next link may have another rate.
    pub fn back(&mut self) {
        self.play = self.memory.start(&SCALES, ESTIMATE);
        self.memory.keep_in_play(&self.play);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Pictures = Pictures {
        size: (1920, 1080),
        rate: 60,
    };

    /// Plays for ten minutes over a network that loses part of what is sent, or does not.
    fn play(rate: &mut BitRate, start: Instant, good: bool) {
        rate.link_opened(start);
        rate.quality(good);
        for second in 1..=600 {
            rate.watch(start + Duration::from_secs(second));
        }
        rate.left();
    }

    #[test]
    fn the_rate_follows_what_the_network_carried_once_the_picture_is_not_seen() -> anyhow::Result<()>
    {
        let cache = tempfile::tempdir()?;
        let open = || {
            BitRate::open(
                Some(cache.path()),
                "office".to_owned(),
                HD.size,
                "quest".to_owned(),
            )
        };
        let start = Instant::now();
        let mut rate = open();
        let first = rate.of(HD);
        assert_eq!(first, 19_906);
        play(&mut rate, start, false);
        assert_eq!(rate.of(HD), first);
        rate.back();
        let lower = rate.of(HD);
        assert_eq!(lower, first * 70 / 100);
        play(&mut rate, start, true);
        drop(rate);
        let mut rate = open();
        for _ in 0..5 {
            assert_eq!(rate.of(HD), lower, "the higher one has just failed");
            play(&mut rate, start, true);
            rate.back();
        }
        assert_eq!(rate.of(HD), first);
        Ok(())
    }

    #[test]
    fn a_link_that_breaks_counts_for_nothing() {
        let start = Instant::now();
        let mut rate = BitRate::open(None, String::new(), HD.size, String::new());
        let first = rate.of(HD);
        for minute in 0..60 {
            let start = start + Duration::from_secs(60 * minute);
            rate.link_opened(start);
            rate.quality(false);
            rate.link_ended();
            rate.watch(start + STRETCH);
        }
        rate.left();
        rate.back();
        assert_eq!(rate.of(HD), first);
    }
}
