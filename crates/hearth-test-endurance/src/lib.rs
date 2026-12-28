//! What the virtual gamepad measures of the console at each round of the endurance scenario, and
//! the harness judges.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The file of the results share that holds one [`Sample`] in JSON on each line.
pub const SAMPLES: &str = "endurance.jsonl";

/// What the console uses on home, with nothing open, at the end of a round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    /// Since the start of the kernel.
    pub uptime_ms: u64,
    /// By control group: each service, of the system or of the player, has its own.
    pub services: BTreeMap<String, Service>,
    /// Memory of the kernel that it cannot take back.
    pub kernel_kib: u64,
    /// Memory of files that are on no disk: `/run`, and what programs and the graphics driver
    /// share.
    pub shared_kib: u64,
    /// All that the kernel could not give to a program, that of its drivers included. What is
    /// compressed counts at its full size, and again as compressed.
    pub used_kib: u64,
    /// What is used of the partition that holds the player's data, but for the journal, which has
    /// a limit of its own.
    pub data_kib: u64,
    pub journal_kib: u64,
    /// What is left of that partition.
    pub free_kib: u64,
    /// Written to the disk since the start.
    pub written_kib: u64,
    /// Time that the processors worked since the start.
    pub processor_ms: u64,
    /// How long the console took to answer the presses of the round, by what they asked for.
    pub answers_ms: BTreeMap<String, u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    /// Memory of its own, compressed or not, without the files that the kernel can read again.
    pub memory_kib: u64,
    /// Open files, sockets included.
    pub files: u64,
    pub threads: u64,
    pub processes: u64,
    /// Had written to the disk by its processes that still run.
    pub written_kib: u64,
}
