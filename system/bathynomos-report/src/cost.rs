//! What BathynomOS takes from the machine, read from the kernel's own accounts.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::Serialize;

/// Where the kernel keeps the account of each unit.
const UNITS: &str = "sys/fs/cgroup";

/// The units of games, whose names go on with a number for each start.
const GAMES: &str = "bathynomos-game-";

/// The unit outside BathynomOS's own names that works for each press.
const INPUT: &str = "inputplumber.service";

/// The memory is in MiB.
#[derive(Default, Serialize)]
pub struct Cost {
    memory: u64,
    /// The least that programs could still take, over the whole start and while a game ran.
    least_left: Option<u64>,
    least_left_in_game: Option<u64>,
    /// By unit, all games being one.
    units: BTreeMap<String, Unit>,
    #[serde(skip)]
    last: Option<Round>,
}

#[derive(Default, Serialize)]
struct Unit {
    /// The most it held, with the files that the kernel keeps for it, as the VM scenarios
    /// count it.
    most_memory: u64,
    /// The most it held of its own, which only compression makes smaller.
    most_own_memory: u64,
    /// Percents of one processor, on average while a game ran.
    processor_in_game: Option<u64>,
    #[serde(skip)]
    in_game: Time,
}

/// Time of the processor over a time of the clock, both in seconds.
#[derive(Default)]
struct Time {
    processor: f64,
    clock: f64,
}

/// What a unit had used when it was read.
#[derive(Clone, Copy, Default)]
struct Use {
    memory: u64,
    own_memory: u64,
    processor: f64,
}

struct Round {
    at: Instant,
    /// By full name, so that a game is never compared with the one before it.
    units: BTreeMap<String, Use>,
}

impl Cost {
    /// Reads the accounts under `root` and adds them up.
    pub fn follow(&mut self, root: &Path) {
        self.add(memory(root), used(root), Instant::now());
    }

    fn add(&mut self, memory: Option<(u64, u64)>, units: BTreeMap<String, Use>, at: Instant) {
        let in_game = units.keys().any(|unit| unit.starts_with(GAMES));
        if let Some((total, left)) = memory {
            self.memory = total;
            let least = |known: Option<u64>| Some(known.map_or(left, |known| known.min(left)));
            self.least_left = least(self.least_left);
            if in_game {
                self.least_left_in_game = least(self.least_left_in_game);
            }
        }
        // A round that a game started or ended in is not its own: the last screen and the
        // launch are in it.
        let same_game = self.last.as_ref().is_some_and(|last| {
            let mut games = units.keys().filter(|unit| unit.starts_with(GAMES));
            games.any(|game| last.units.contains_key(game))
        });
        for (name, now) in &units {
            let unit = self.units.entry(label(name).to_owned()).or_default();
            unit.most_memory = unit.most_memory.max(now.memory);
            unit.most_own_memory = unit.most_own_memory.max(now.own_memory);
            let before = self
                .last
                .as_ref()
                .and_then(|last| Some((last.at, last.units.get(name)?)));
            if same_game && let Some((since, before)) = before {
                unit.in_game.processor += (now.processor - before.processor).max(0.0);
                unit.in_game.clock += (at - since).as_secs_f64();
                unit.processor_in_game = unit.in_game.percents();
            }
        }
        self.last = Some(Round { at, units });
    }
}

impl Time {
    fn percents(&self) -> Option<u64> {
        (self.clock > 0.0).then(|| (self.processor / self.clock * 100.0).round() as u64)
    }
}

fn label(unit: &str) -> &str {
    if unit.starts_with(GAMES) {
        "game"
    } else {
        unit
    }
}

/// The memory of the machine, and what programs could still take of it.
fn memory(root: &Path) -> Option<(u64, u64)> {
    let memory = fs::read_to_string(root.join("proc/meminfo")).ok()?;
    let mebibytes = |name| Some(value(&memory, name)? >> 10);
    Some((mebibytes("MemTotal:")?, mebibytes("MemAvailable:")?))
}

/// The services of BathynomOS that run, by name.
fn used(root: &Path) -> BTreeMap<String, Use> {
    let mut units = BTreeMap::new();
    let mut directories = vec![root.join(UNITS)];
    while let Some(directory) = directories.pop() {
        let entries = fs::read_dir(&directory).into_iter().flatten().flatten();
        for entry in entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours =
                name.starts_with("bathynomos-") && name.ends_with(".service") || name == INPUT;
            if !ours {
                directories.push(entry.path());
            } else if let Some(used) = account(&entry.path()) {
                units.insert(name, used);
            }
        }
    }
    units
}

/// `None` for a unit that ends meanwhile.
fn account(unit: &Path) -> Option<Use> {
    let read = |file| fs::read_to_string(unit.join(file)).ok();
    let memory = read("memory.stat")?;
    let compressed = read("memory.swap.current")
        .and_then(|bytes| bytes.trim().parse().ok())
        .unwrap_or(0);
    Some(Use {
        memory: read("memory.peak")?.trim().parse::<u64>().ok()? >> 20,
        own_memory: (value(&memory, "anon")? + value(&memory, "shmem")? + compressed) >> 20,
        processor: value(&read("cpu.stat")?, "usage_usec")? as f64 / 1e6,
    })
}

/// The number that follows `name` at the start of a line.
fn value(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == name).then(|| words.next()?.parse().ok())?
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use anyhow::Result;

    use super::*;

    const SESSION: &str = "user.slice/user-1000.slice/user@1000.service";

    fn unit(root: &Path, path: &str, mib: u64, seconds: u64) -> Result<()> {
        let directory = root.join(UNITS).join(path);
        fs::create_dir_all(&directory)?;
        let bytes = mib << 20;
        fs::write(directory.join("memory.peak"), format!("{}\n", 2 * bytes))?;
        fs::write(
            directory.join("memory.stat"),
            format!("anon {bytes}\nfile 7\nshmem 0\ninactive_anon 5\n"),
        )?;
        fs::write(
            directory.join("cpu.stat"),
            format!("usage_usec {}\nuser_usec 1\n", seconds * 1_000_000),
        )?;
        Ok(())
    }

    fn left(root: &Path, mib: u64) -> Result<()> {
        fs::create_dir_all(root.join("proc"))?;
        let (total, left) = (1024 << 10, mib << 10);
        fs::write(
            root.join("proc/meminfo"),
            format!("MemTotal:  {total} kB\nMemFree: 1 kB\nMemAvailable: {left} kB\n"),
        )?;
        Ok(())
    }

    #[test]
    fn the_highest_memory_and_the_processor_time_of_games_are_kept() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let shell = format!("{SESSION}/session.slice/bathynomos-shell.service");
        let game = |id| {
            format!(
                "{SESSION}/bathynomos.slice/bathynomos-games.slice/bathynomos-game-{id}.service"
            )
        };
        let start = Instant::now();
        let mut cost = Cost::default();
        let mut read = |after: u64| {
            cost.add(memory(root), used(root), start + Duration::from_secs(after));
        };

        left(root, 300)?;
        unit(root, &shell, 200, 10)?;
        unit(root, "system.slice/inputplumber.service", 9, 1)?;
        unit(root, "system.slice/other.service", 9, 1)?;
        read(0);
        // The first game starts.
        left(root, 500)?;
        unit(root, &shell, 150, 11)?;
        unit(root, &game(1), 60, 1)?;
        read(10);
        left(root, 400)?;
        unit(root, &shell, 150, 12)?;
        unit(root, &game(1), 70, 6)?;
        read(20);
        // Another one takes its place.
        fs::remove_dir_all(root.join(UNITS).join(game(1)))?;
        unit(root, &game(2), 50, 2)?;
        read(30);

        assert_eq!((cost.memory, cost.least_left), (1024, Some(300)));
        assert_eq!(cost.least_left_in_game, Some(400));
        let names: Vec<_> = cost.units.keys().map(String::as_str).collect();
        assert_eq!(names, ["bathynomos-shell.service", "game", INPUT]);
        let shell = &cost.units["bathynomos-shell.service"];
        assert_eq!((shell.most_memory, shell.most_own_memory), (400, 200));
        // One second over the ten between the two rounds of the first game.
        assert_eq!(shell.processor_in_game, Some(10));
        let game = &cost.units["game"];
        assert_eq!(game.most_own_memory, 70);
        assert_eq!(game.processor_in_game, Some(50));
        Ok(())
    }

    #[test]
    fn a_kernel_without_accounts_leaves_them_out() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut cost = Cost::default();
        cost.follow(root.path());
        assert!(cost.units.is_empty());
        assert_eq!(cost.least_left, None);
        toml::to_string(&cost)?;
        Ok(())
    }
}
