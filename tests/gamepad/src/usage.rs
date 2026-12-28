//! What the console uses, as the kernel counts it.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use bathynomos_test_endurance::{Sample, Service};
use rustix::fs::statvfs;
use rustix::param::{clock_ticks_per_second, page_size};

/// Where the player's data is, and the journal, on the same partition.
const DATA: &str = "/var/lib/bathynomos";
const JOURNAL: &str = "/var/log/journal";

/// The internal disk of the virtual machine, whose written sectors the kernel counts, each of 512
/// bytes.
const DISK: &str = "/sys/class/block/vda/stat";
const WRITTEN_SECTORS: usize = 6;

/// What the names of the harness's own units hold.
const HARNESS: &str = "/bathynomos-vm-";

/// Memory in `/proc/<pid>/smaps_rollup` that no file on a disk holds: what several processes share
/// counts for each in part.
const OWN_MEMORY: [&str; 3] = ["Pss_Anon:", "Pss_Shmem:", "SwapPss:"];
/// What the report on the memory tells of each process: its own memory, the part of it in huge
/// pages, and the files it maps.
const MAPPED_MEMORY: [&str; 5] = [
    "Pss_Anon:",
    "AnonHugePages:",
    "Pss_Shmem:",
    "SwapPss:",
    "Pss_File:",
];
/// Memory in `/proc/meminfo` that the kernel cannot take back.
const KERNEL_MEMORY: [&str; 4] = ["SUnreclaim:", "KernelStack:", "PageTables:", "Percpu:"];

/// The memory that the kernel can give at once, in KiB. `MemAvailable` leaves out the free pages
/// that each processor keeps in a list of its own, up to tens of MiB after a large release, though
/// the kernel empties these lists when memory runs short.
pub fn available_kib() -> Result<u64> {
    let available = sum_of(&fs::read_to_string("/proc/meminfo")?, &["MemAvailable:"]);
    let listed_pages = sum_of(&fs::read_to_string("/proc/zoneinfo")?, &["count:"]);
    Ok(available + listed_pages * page_size() as u64 / 1024)
}

/// Measures the console, which took `answers_ms` to answer the presses of the last round.
pub fn measure(answers_ms: BTreeMap<String, u64>) -> Result<Sample> {
    let memory = fs::read_to_string("/proc/meminfo")?;
    let data = statvfs(DATA).with_context(|| format!("reading the space of {DATA}"))?;
    let kib = |blocks: u64| blocks * data.f_frsize / 1024;
    let journal_kib = size(Path::new(JOURNAL))? / 1024;
    Ok(Sample {
        uptime_ms: uptime_ms()?,
        services: services()?,
        kernel_kib: sum_of(&memory, &KERNEL_MEMORY),
        shared_kib: sum_of(&memory, &["Shmem:"]),
        used_kib: sum_of(&memory, &["MemTotal:", "SwapTotal:"])
            .saturating_sub(available_kib()? + sum_of(&memory, &["SwapFree:"])),
        data_kib: kib(data.f_blocks - data.f_bfree).saturating_sub(journal_kib),
        journal_kib,
        free_kib: kib(data.f_bavail),
        written_kib: written_kib()?,
        processor_ms: processor_ms()?,
        answers_ms,
    })
}

/// What holds the memory: the figures of the kernel, then a line for each process, the largest
/// first.
pub fn memory_report() -> Result<String> {
    let mut report = fs::read_to_string("/proc/meminfo")?;
    let mut held: Vec<_> = processes()?
        .iter()
        .filter_map(|path| held_by(path))
        .collect();
    held.sort_unstable_by(|a, b| b.cmp(a));
    for (_, line) in held {
        report.push_str(&line);
        report.push('\n');
    }
    Ok(report)
}

/// The memory of its own that `process` holds, in KiB, and the line that describes all it maps.
fn held_by(process: &Path) -> Option<(u64, String)> {
    let memory = memory_of(process)?;
    let name = fs::read_to_string(process.join("comm")).ok()?;
    let mut line = format!("{} {}", process.file_name()?.display(), name.trim_end());
    for field in MAPPED_MEMORY {
        line.push_str(&format!(" {field} {} kB", sum_of(&memory, &[field])));
    }
    Some((sum_of(&memory, &OWN_MEMORY), line))
}

/// What the kernel sums up of the memory that `process` maps. One of the kernel maps none, and
/// any other may have ended.
fn memory_of(process: &Path) -> Option<String> {
    fs::read_to_string(process.join("smaps_rollup"))
        .ok()
        .filter(|memory| !memory.is_empty())
}

fn processes() -> Result<Vec<PathBuf>> {
    let mut processes = Vec::new();
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let is_process = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_digit()));
        if is_process {
            processes.push(entry.path());
        }
    }
    Ok(processes)
}

/// What the processes of each control group use, those of the kernel and of the harness aside.
fn services() -> Result<BTreeMap<String, Service>> {
    let mut services: BTreeMap<String, Service> = BTreeMap::new();
    for process in processes()? {
        if let Some((group, used)) = used_by(&process)
            && !group.contains(HARNESS)
        {
            let service = services.entry(group).or_default();
            service.memory_kib += used.memory_kib;
            service.files += used.files;
            service.threads += used.threads;
            service.processes += used.processes;
            service.written_kib += used.written_kib;
        }
    }
    Ok(services)
}

fn used_by(process: &Path) -> Option<(String, Service)> {
    let read = |name| fs::read_to_string(process.join(name)).ok();
    let count = |name| Some(fs::read_dir(process.join(name)).ok()?.count() as u64);
    let memory = memory_of(process)?;
    let groups = read("cgroup")?;
    let group = groups.lines().find_map(|line| line.strip_prefix("0::"))?;
    let used = Service {
        memory_kib: sum_of(&memory, &OWN_MEMORY),
        files: count("fd")?,
        threads: count("task")?,
        processes: 1,
        written_kib: sum_of(&read("io")?, &["write_bytes:"]) / 1024,
    };
    Some((group.to_owned(), used))
}

/// The sum of the lines of `text` that start with one of `names`, in the unit of these lines.
fn sum_of(text: &str, names: &[&str]) -> u64 {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            words.next().filter(|name| names.contains(name))?;
            words.next()?.parse::<u64>().ok()
        })
        .sum()
}

fn uptime_ms() -> Result<u64> {
    let uptime = fs::read_to_string("/proc/uptime")?;
    let seconds: f64 = uptime
        .split_whitespace()
        .next()
        .context("the kernel does not tell its uptime")?
        .parse()?;
    Ok((seconds * 1000.0) as u64)
}

fn written_kib() -> Result<u64> {
    let counts = fs::read_to_string(DISK)?;
    let sectors: u64 = counts
        .split_whitespace()
        .nth(WRITTEN_SECTORS)
        .context("the kernel does not count what is written")?
        .parse()?;
    Ok(sectors / 2)
}

/// User, nice, system, then idle and waiting for a disk, which do not count, then interrupts of
/// both kinds.
fn processor_ms() -> Result<u64> {
    let counts = fs::read_to_string("/proc/stat")?;
    let ticks: Vec<u64> = counts
        .lines()
        .next()
        .context("the kernel does not count the time of its processors")?
        .split_whitespace()
        .skip(1)
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    let worked: u64 = [0, 1, 2, 5, 6]
        .iter()
        .filter_map(|&index| ticks.get(index))
        .sum();
    Ok(worked * 1000 / clock_ticks_per_second())
}

/// What the files below `directory` take on the disk, in bytes.
fn size(directory: &Path) -> Result<u64> {
    let mut size = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        size += if metadata.is_dir() {
            self::size(&entry.path())?
        } else {
            metadata.blocks() * 512
        };
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_the_named_lines() {
        let text = "Pss:  900 kB\nPss_Anon:  100 kB\nPss_File:  700 kB\nPss_Shmem: 20 kB\n\
                    SwapPss:  3 kB\n";
        assert_eq!(sum_of(text, &OWN_MEMORY), 123);
    }

    #[test]
    fn reports_what_the_kernel_and_this_process_hold() -> Result<()> {
        let report = memory_report()?;
        assert!(report.contains("MemAvailable:"));
        let this = format!("{} ", std::process::id());
        let line = report.lines().find(|line| line.starts_with(&this));
        assert!(line.is_some_and(|line| line.contains("AnonHugePages: ")));
        Ok(())
    }

    #[test]
    fn finds_what_this_process_uses() -> Result<()> {
        let (_, used) = used_by(Path::new("/proc/self")).context("this process is not found")?;
        assert_eq!(used.processes, 1);
        assert!(used.memory_kib > 0 && used.files > 0 && used.threads > 0);
        assert!(uptime_ms()? > 0 && processor_ms()? > 0);
        Ok(())
    }
}
