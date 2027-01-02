//! What the console does and holds while a game runs and nobody touches the controller.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use std::{fs, thread};

use anyhow::{Context, Result, ensure};

use crate::usage;

/// How long the wake-ups are counted.
const LENGTH: Duration = Duration::from_secs(10);
/// A program at rest only answers its watchdog and a few timers. One poll or animation left
/// running wakes it a hundred times a second.
const MOST_PER_SECOND: u64 = 10;

/// The most memory that the whole system takes during a small game, that game included, in
/// MiB (ADR 0098). It leaves 370 on a machine of 1 GB before anything is compressed.
const MOST_MEMORY: u64 = 510;

/// A service that has nothing to do for a running game.
pub struct Service {
    pub name: &'static str,
    /// The options of systemctl that select its service manager.
    pub manager: &'static [&'static str],
}

/// Counts how often each of `services` wakes the processor, and fails if one is not at rest.
pub fn check(services: &[Service]) -> Result<()> {
    let processes = services
        .iter()
        .map(Service::main_process)
        .collect::<Result<Vec<_>>>()?;
    let count = || {
        processes
            .iter()
            .map(|process| wake_ups(process))
            .collect::<Result<Vec<_>>>()
    };
    let before = count()?;
    thread::sleep(LENGTH);
    for ((service, before), after) in services.iter().zip(before).zip(count()?) {
        let total: u64 = after
            .iter()
            .map(|(thread, count)| count.saturating_sub(before.get(thread).copied().unwrap_or(0)))
            .sum();
        let each_second = total / LENGTH.as_secs();
        println!("{} woke up {each_second} times a second", service.name);
        ensure!(
            each_second <= MOST_PER_SECOND,
            "{} is not at rest during a game: at most {MOST_PER_SECOND} times a second",
            service.name
        );
    }
    Ok(())
}

/// Fails if the system takes too much memory from the game, or has no compressed swap to give
/// it more.
pub fn check_memory() -> Result<()> {
    let memory = fs::read_to_string("/proc/meminfo")?;
    let mebibytes = |name| {
        memory
            .lines()
            .find_map(|line| {
                line.strip_prefix(name)?
                    .strip_suffix("kB")?
                    .trim()
                    .parse()
                    .ok()
            })
            .map(|kibibytes: u64| kibibytes / 1024)
            .with_context(|| format!("the kernel does not tell {name}"))
    };
    ensure!(mebibytes("SwapTotal:")? > 0, "there is no compressed swap");
    let left = usage::available_kib()? / 1024;
    let taken = mebibytes("MemTotal:")? - left;
    println!("the system and a small game take {taken} MiB of memory, and leave {left}");
    // From a run that passes too: what a failed one holds more shows against it.
    println!("{}", usage::memory_report()?);
    ensure!(
        taken <= MOST_MEMORY,
        "the system takes too much memory from the game: at most {MOST_MEMORY} MiB"
    );
    Ok(())
}

impl Service {
    fn main_process(&self) -> Result<String> {
        let output = Command::new("systemctl")
            .args(self.manager)
            .args(["show", "--property=MainPID", "--value", self.name])
            .output()
            .context("running systemctl")?;
        let process = String::from_utf8(output.stdout)?.trim().to_owned();
        ensure!(
            output.status.success() && !matches!(process.as_str(), "" | "0"),
            "{} does not run",
            self.name
        );
        Ok(process)
    }
}

/// How often each thread of `process` has waited for something so far.
fn wake_ups(process: &str) -> Result<HashMap<OsString, u64>> {
    let mut counts = HashMap::new();
    for thread in fs::read_dir(Path::new("/proc").join(process).join("task"))? {
        let thread = thread?;
        // The thread may have ended meanwhile.
        let Ok(status) = fs::read_to_string(thread.path().join("status")) else {
            continue;
        };
        let count = status
            .lines()
            .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"))
            .context("the kernel does not count the wake-ups")?
            .trim()
            .parse()?;
        counts.insert(thread.file_name(), count);
    }
    Ok(counts)
}
