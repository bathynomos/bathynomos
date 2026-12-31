//! The guest journal of the current boot, read in order as it grows.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// The field that tells where an entry is in the journal.
const CURSOR: &str = "__CURSOR";

/// A journal entry's text fields.
type Entry = HashMap<String, String>;

/// An entry to wait for: what `identifier` logs with exactly `message` and `fields`.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub identifier: &'static str,
    pub message: &'static str,
    pub fields: &'static [(&'static str, &'static str)],
}

impl Event {
    fn matches(&self, entry: &Entry) -> bool {
        field(entry, "SYSLOG_IDENTIFIER") == Some(self.identifier)
            && field(entry, "MESSAGE").map(without_header) == Some(self.message)
            && self
                .fields
                .iter()
                .all(|&(name, value)| field(entry, name) == Some(value))
    }
}

/// Follows the journal from the start of the boot. Each wait consumes the
/// entries up to the one it found, so that a sequence of waits matches events
/// in the order they happened, however early they were logged.
pub struct Journal {
    child: Child,
    entries: Receiver<Result<Entry>>,
}

impl Journal {
    /// Reads every boot (`--merge`; `--follow` alone implies `--boot`) and keeps this one here.
    /// journald counts an entry in its file before it links it to its fields: a journalctl with a
    /// filter that wakes in between finds nothing, and skips the file until its next entry.
    pub fn follow() -> Result<Self> {
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .context("reading the identifier of the boot")?
            .trim()
            .replace('-', "");
        let mut child = Command::new("journalctl")
            .args(["--merge", "--follow", "--no-tail", "--output=json"])
            .stdout(Stdio::piped())
            .spawn()
            .context("starting journalctl")?;
        let stdout = child.stdout.take().context("journalctl has no output")?;
        let (sender, entries) = mpsc::channel();
        thread::spawn(move || {
            let this_boot = |entry: &Entry| field(entry, "_BOOT_ID") == Some(&boot);
            let mut last = None;
            for line in BufReader::new(stdout).lines() {
                let read = line
                    .context("reading journalctl's output")
                    .and_then(|line| parse(&line))
                    .and_then(|entry| with_skipped(last.as_ref(), entry));
                let read = match read {
                    Ok(read) => read,
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        break;
                    }
                };
                last = read.last().filter(|entry| this_boot(entry)).cloned();
                for entry in read {
                    if this_boot(&entry) && sender.send(Ok(entry)).is_err() {
                        return;
                    }
                }
            }
        });
        Ok(Self { child, entries })
    }

    /// Waits until each of `events` was logged, in any order: programs log on their own, so
    /// two that follow from the same press have no order between them.
    pub fn wait(&mut self, events: &[Event], timeout: Duration) -> Result<()> {
        self.wait_without(events, &[], timeout)
    }

    /// Waits for `events`, and fails if any of `refused` is logged before the last of them.
    pub fn wait_without(
        &mut self,
        events: &[Event],
        refused: &[Event],
        timeout: Duration,
    ) -> Result<()> {
        let mut awaited = events.to_vec();
        let deadline = Instant::now() + timeout;
        while !awaited.is_empty() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.entries.recv_timeout(remaining) {
                Ok(entry) => {
                    let entry = entry?;
                    check(&entry, refused)?;
                    awaited.retain(|event| !event.matches(&entry));
                }
                Err(RecvTimeoutError::Timeout) => {
                    bail!("not logged within {timeout:?}: {awaited:?}")
                }
                Err(RecvTimeoutError::Disconnected) => bail!("journalctl stopped"),
            }
        }
        Ok(())
    }

    /// Fails if any of `refused` was logged since the last wait.
    pub fn refuse(&mut self, refused: &[Event]) -> Result<()> {
        while let Ok(entry) = self.entries.try_recv() {
            check(&entry?, refused)?;
        }
        Ok(())
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `entry`, after those that journalctl skipped since `last`. The programs of the player log to
/// a file of their own, and journalctl looks at one file after the other: an entry written to
/// the first once it has looked there, before one that it then finds in the second, is never
/// shown. journald numbers all of them in one sequence, which tells once a later entry comes,
/// and a journalctl that starts after both finds them.
fn with_skipped(last: Option<&Entry>, entry: Entry) -> Result<Vec<Entry>> {
    let Some(cursor) = last.and_then(|last| skipped_after(last, &entry)) else {
        return Ok(vec![entry]);
    };
    let mut child = Command::new("journalctl")
        .args(["--merge", "--output=json", "--after-cursor", cursor])
        .stdout(Stdio::piped())
        .spawn()
        .context("starting journalctl for the entries that it skipped")?;
    let stdout = child.stdout.take().context("journalctl has no output")?;
    let entries = up_to(&entry, BufReader::new(stdout).lines());
    child.kill().context("stopping journalctl")?;
    child.wait().context("waiting for journalctl")?;
    entries
}

/// The entries of `lines` until `entry`, included.
fn up_to(entry: &Entry, lines: impl Iterator<Item = io::Result<String>>) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for line in lines {
        let read = parse(&line.context("reading the entries that journalctl skipped")?)?;
        let found = field(&read, CURSOR) == field(entry, CURSOR);
        entries.push(read);
        if found {
            return Ok(entries);
        }
    }
    bail!("journalctl does not show again an entry that it showed")
}

/// The cursor of `last` if entries of the same sequence are missing between it and `entry`.
fn skipped_after<'a>(last: &'a Entry, entry: &Entry) -> Option<&'a str> {
    let number = |entry| field(entry, "__SEQNUM")?.parse::<u64>().ok();
    let same_sequence = field(last, "__SEQNUM_ID") == field(entry, "__SEQNUM_ID");
    (same_sequence && number(entry)? > number(last)? + 1)
        .then(|| field(last, CURSOR))
        .flatten()
}

/// Fails if `entry` is any of `refused`.
fn check(entry: &Entry, refused: &[Event]) -> Result<()> {
    match refused.iter().find(|event| event.matches(entry)) {
        Some(event) => bail!("logged out of place: {event:?}"),
        None => Ok(()),
    }
}

fn field<'a>(entry: &'a Entry, name: &str) -> Option<&'a str> {
    entry.get(name).map(String::as_str)
}

/// `message` without the `[<time> <level> <module>] ` that InputPlumber starts its own with.
fn without_header(message: &str) -> &str {
    message
        .strip_prefix('[')
        .and_then(|rest| rest.split_once("] "))
        .map_or(message, |(_, text)| text)
}

/// The text fields of one line of `journalctl --output=json`; fields that are
/// not valid UTF-8 come as byte arrays and are left out.
fn parse(line: &str) -> Result<Entry> {
    let Value::Object(fields) = serde_json::from_str(line).context("parsing a journal entry")?
    else {
        bail!("a journal entry is not an object: {line}");
    };
    Ok(fields
        .into_iter()
        .filter_map(|(name, value)| match value {
            Value::String(text) => Some((name, text)),
            _ => None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_text_fields() -> Result<()> {
        let entry = parse(
            r#"{"MESSAGE":"home shown","SYSLOG_IDENTIFIER":"bathynomos-shell","RAW":[1,2]}"#,
        )?;
        assert_eq!(field(&entry, "MESSAGE"), Some("home shown"));
        assert_eq!(field(&entry, "SYSLOG_IDENTIFIER"), Some("bathynomos-shell"));
        assert_eq!(field(&entry, "RAW"), None);
        Ok(())
    }

    #[test]
    fn tells_a_gap_in_a_sequence() -> Result<()> {
        let entry = |id: &str, number: u64| {
            parse(&format!(
                r#"{{"__CURSOR":"{id}{number}","__SEQNUM":"{number}","__SEQNUM_ID":"{id}"}}"#
            ))
        };
        let last = entry("a", 7)?;
        assert_eq!(skipped_after(&last, &entry("a", 8)?), None);
        assert_eq!(skipped_after(&last, &entry("a", 9)?), Some("a7"));
        assert_eq!(skipped_after(&last, &entry("b", 9)?), None);
        Ok(())
    }

    #[test]
    fn reads_the_skipped_entries_in_order_up_to_the_known_one() -> Result<()> {
        let line = |number: u32| format!(r#"{{"__CURSOR":"{number}"}}"#);
        let lines = |numbers: [u32; 3]| numbers.map(|number| Ok(line(number)));
        let entry = parse(&line(9))?;
        let read = up_to(&entry, lines([8, 9, 10]).into_iter())?;
        let cursors: Vec<_> = read.iter().map(|entry| field(entry, CURSOR)).collect();
        assert_eq!(cursors, [Some("8"), Some("9")]);
        assert!(up_to(&entry, lines([6, 7, 8]).into_iter()).is_err());
        Ok(())
    }

    #[test]
    fn leaves_the_header_of_a_message_out() {
        let message = "[2026-12-22T00:12:07Z INFO  inputplumber::input::manager] Finished";
        assert_eq!(without_header(message), "Finished");
        assert_eq!(without_header("home shown"), "home shown");
    }

    #[test]
    fn refuses_what_is_not_an_object() {
        assert!(parse("[]").is_err());
        assert!(parse("not json").is_err());
    }
}
