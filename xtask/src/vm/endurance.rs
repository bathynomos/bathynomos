//! What the console uses hour after hour, from the samples of the endurance scenario. A figure
//! that only moves up and down passes, however much it moves. One that grows fails if the growth
//! is both established and too large.
//!
//! **Established**, in one of three ways:
//!
//! - in the last run, if the figure carries on growing ([`carries_on`]): the Mann-Kendall test
//!   tells it from noise, and each third of the run must grow, since that test takes each sample
//!   for independent, and a single step up, such as a file opened once and for all, would pass it;
//! - in all the runs that followed each other on one disk, if the slopes of the runs agree
//!   ([`agree`]) and each third of them grows too. Each run starts the console anew, so chance
//!   in one says nothing of the others, and a leak too slow for one run shows. The slope is then
//!   the smaller of that of the runs and that of their second half: a cache that fills is over in
//!   the second, and a single late step hardly shows in the first;
//! - from one run to the next, if what a run uses carries on growing: what stays on the disk can
//!   weigh on every start.
//!
//! **Too large**: the slope, carried on for as long as the plan asks the console to run
//! ([`HORIZON_HOURS`]), breaks the [`Limit`] of the figure.
//!
//! One run cannot tell a slow leak from memory that drifts by chance. It only fails for one that
//! would leave a game no memory, and no longer fails by itself once there are enough runs to
//! compare.
//!
//! What is used in the first hour of a run is left out: programs fill their caches.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use bathynomos_test_endurance::{SAMPLES, Sample, Service};
use serde::Serialize;

/// The exit criterion of the beta: 72 hours, and no growth after the first.
const HORIZON_HOURS: f64 = 72.0;
const WARM_UP_HOURS: f64 = 1.0;

/// Standard deviations over which chance is excluded: once in 20,000 figures, when a run has some
/// two hundred.
const CERTAINTY: f64 = 3.9;
/// The fewest values with which one that grows each time reaches [`CERTAINTY`].
const FEWEST_VALUES: usize = 10;
/// The fewest samples of a run: some figures are what changed from one to the next.
const FEWEST_SAMPLES: usize = FEWEST_VALUES + 1;
/// The fewest runs whose slopes are compared.
const FEWEST_RUNS: usize = 5;

/// The longest run that surely ends within the first hour, to try the scenario.
const LONGEST_TRIAL: Duration = Duration::from_secs(45 * 60);
/// The shortest run with [`FEWEST_SAMPLES`] after the first hour, for rounds of up to 13 minutes.
const SHORTEST: Duration = Duration::from_secs(210 * 60);

/// What a small game leaves on a machine with 1 GB of memory (ADR 0098).
const MEMORY_LEFT_KIB: f64 = 320.0 * 1024.0;

const HOURS_IN_A_YEAR: f64 = 365.0 * 24.0;

/// How much a figure may grow.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Limit {
    /// Not at all: nothing on the console opens more and more files, or starts more and more
    /// threads or processes, for a good reason, and each program has a limit to them.
    None,
    /// By a tenth of [`MEMORY_LEFT_KIB`] in 72 hours, or by all of it as far as one run can tell.
    Memory,
    /// By what is left of the smallest disk that the console can be installed on, that of the
    /// virtual machine, in a year.
    Disk { left: f64 },
    /// By as much again in 72 hours: a round that asks for the same must cost the same.
    Twice,
}

/// The values of a figure in one run.
struct Series {
    name: String,
    limit: Limit,
    hours: Vec<f64>,
    values: Vec<f64>,
}

/// The runs over which a figure is judged.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Span {
    Last,
    Each,
    Between,
}

/// One figure over one span.
#[derive(Debug, Serialize)]
pub struct Figure {
    name: String,
    span: Span,
    first: f64,
    last: f64,
    growth_per_hour: f64,
    established: bool,
    too_large: bool,
}

/// What the runs tell.
#[derive(Debug, Serialize)]
pub struct Endurance {
    /// Of all the runs.
    hours: f64,
    runs: usize,
    rounds: usize,
    /// Empty when the last run ended with its first hour.
    figures: Vec<Figure>,
}

/// Refuses a length after which nothing could be told.
pub fn check_length(length: Duration) -> Result<()> {
    ensure!(
        length <= LONGEST_TRIAL || length >= SHORTEST,
        "the endurance scenario lasts at least {} minutes to tell what grows, or at most {} to be \
         tried",
        SHORTEST.as_secs() / 60,
        LONGEST_TRIAL.as_secs() / 60
    );
    Ok(())
}

impl Endurance {
    /// Adds what the guest measured into `results` to `samples`, which holds those of the runs
    /// before on the same disk, and reads them all.
    pub fn read(results: &Path, samples: &Path) -> Result<Self> {
        let measured = results.join(SAMPLES);
        let measured = fs::read_to_string(&measured)
            .with_context(|| format!("failed to read {}", measured.display()))?;
        let context = || format!("failed to add to {}", samples.display());
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(samples)
            .and_then(|mut file| file.write_all(measured.as_bytes()))
            .with_context(context)?;
        let samples = fs::read_to_string(samples)
            .with_context(context)?
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<Sample>, _>>()
            .with_context(context)?;
        Self::of(&samples)
    }

    fn of(samples: &[Sample]) -> Result<Self> {
        // The time since the start goes back when another run starts.
        let runs: Vec<&[Sample]> = samples
            .chunk_by(|sample, next| sample.uptime_ms < next.uptime_ms)
            .collect();
        let warm: Vec<Vec<&Sample>> = runs
            .iter()
            .map(|run| {
                run.iter()
                    .filter(|sample| hours(sample) >= WARM_UP_HOURS)
                    .collect()
            })
            .collect();
        let last = warm.last().context("no round was played")?;
        let figures = if last.is_empty() {
            Vec::new()
        } else {
            for run in &warm {
                ensure!(
                    run.len() >= FEWEST_SAMPLES,
                    "{} rounds after the first hour cannot tell growth from chance: at least \
                     {FEWEST_SAMPLES}",
                    run.len()
                );
            }
            let series: Vec<Vec<Series>> = warm.iter().map(|run| series(run)).collect();
            figures(&series)
        };
        Ok(Self {
            hours: runs.iter().filter_map(|run| run.last()).map(hours).sum(),
            runs: runs.len(),
            rounds: samples.len(),
            figures,
        })
    }

    pub fn check(&self) -> Result<()> {
        let grown: Vec<String> = self
            .figures
            .iter()
            .filter(|figure| figure.established && figure.too_large)
            .filter(|figure| figure.span != Span::Last || self.runs < FEWEST_RUNS)
            .map(Figure::to_string)
            .collect();
        ensure!(
            grown.is_empty(),
            "the console uses more and more: {}",
            grown.join("; ")
        );
        Ok(())
    }
}

impl fmt::Display for Endurance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} rounds in {:.1} hours, runs: {}",
            self.rounds, self.hours, self.runs
        )?;
        if self.figures.is_empty() {
            return write!(f, ", too short to tell what grows");
        }
        let growing = self.figures.iter().filter(|figure| figure.established);
        for figure in growing {
            write!(f, "\ngrows: {figure}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Figure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let span = match self.span {
            Span::Last => "in the last run",
            Span::Each => "in each run",
            Span::Between => "from one run to the next",
        };
        write!(
            f,
            "{} {span}, from {:.0} to {:.0}, {:+.1} an hour",
            self.name, self.first, self.last, self.growth_per_hour
        )
    }
}

fn hours(sample: &Sample) -> f64 {
    sample.uptime_ms as f64 / 3_600_000.0
}

/// What each figure was in one run.
fn series(samples: &[&Sample]) -> Vec<Series> {
    let hours: Vec<f64> = samples.iter().map(|sample| hours(sample)).collect();
    let mut series = Vec::new();
    let mut add = |name: String, limit, values: Vec<f64>| {
        let hours = hours[hours.len() - values.len()..].to_vec();
        series.push(Series {
            name,
            limit,
            hours,
            values,
        });
    };
    let mut add_service = |name: &str, services: &[Service]| {
        let mut add = |what, limit, value: fn(&Service) -> u64| {
            let values = services.iter().map(|used| value(used) as f64).collect();
            add(format!("{what} of {name}"), limit, values);
        };
        add("memory (KiB)", Limit::Memory, |used| used.memory_kib);
        add("open files", Limit::None, |used| used.files);
        add("threads", Limit::None, |used| used.threads);
        add("processes", Limit::None, |used| used.processes);
    };

    let all: Vec<Service> = samples.iter().map(|sample| total(sample)).collect();
    add_service("all programs", &all);
    // One that comes and goes counts in the total only.
    let lasting = samples.first().map(|first| first.services.keys());
    let mut written = Vec::new();
    for name in lasting.into_iter().flatten() {
        let used: Option<Vec<Service>> = samples
            .iter()
            .map(|sample| sample.services.get(name).copied())
            .collect();
        if let Some(used) = used {
            add_service(name, &used);
            written.push((name, changes(used.iter().map(|used| used.written_kib))));
        }
    }

    let each = |value: fn(&Sample) -> u64| -> Vec<f64> {
        samples.iter().map(|sample| value(sample) as f64).collect()
    };
    let by_round = |value: fn(&Sample) -> u64| changes(samples.iter().map(|sample| value(sample)));
    for (name, values) in written {
        add(
            format!("written in a round (KiB) by {name}"),
            Limit::Twice,
            values,
        );
    }
    add(
        "memory of the kernel (KiB)".to_owned(),
        Limit::Memory,
        each(|sample| sample.kernel_kib),
    );
    add(
        "memory of files and shared (KiB)".to_owned(),
        Limit::Memory,
        each(|sample| sample.shared_kib),
    );
    add(
        "memory in all (KiB)".to_owned(),
        Limit::Memory,
        each(|sample| sample.used_kib),
    );
    let left = samples.last().map_or(0, |sample| sample.free_kib) as f64;
    add(
        "disk without the journal (KiB)".to_owned(),
        Limit::Disk { left },
        each(|sample| sample.data_kib),
    );
    add(
        "written in a round (KiB)".to_owned(),
        Limit::Twice,
        by_round(|sample| sample.written_kib),
    );
    add(
        "processor time of a round (ms)".to_owned(),
        Limit::Twice,
        by_round(|sample| sample.processor_ms),
    );
    let asked = samples.first().map(|first| first.answers_ms.keys());
    for what in asked.into_iter().flatten() {
        let values = samples
            .iter()
            .map(|sample| sample.answers_ms.get(what).copied().unwrap_or_default() as f64)
            .collect();
        add(format!("time to answer: {what} (ms)"), Limit::Twice, values);
    }
    series
}

/// How much each value of a count that only rises is above the one before.
fn changes(values: impl Iterator<Item = u64> + Clone) -> Vec<f64> {
    let later = values.clone().skip(1);
    values
        .zip(later)
        .map(|(value, next)| next.saturating_sub(value) as f64)
        .collect()
}

fn total(sample: &Sample) -> Service {
    sample
        .services
        .values()
        .fold(Service::default(), |total, used| Service {
            memory_kib: total.memory_kib + used.memory_kib,
            files: total.files + used.files,
            threads: total.threads + used.threads,
            processes: total.processes + used.processes,
            ..total
        })
}

/// Judges what each figure was in each of `runs`.
fn figures(runs: &[Vec<Series>]) -> Vec<Figure> {
    let mut figures = Vec::new();
    for last in runs.iter().next_back().into_iter().flatten() {
        let growth = median_slope(&last.hours, &last.values);
        let established = carries_on(&last.hours, &last.values);
        figures.push(last.figure(Span::Last, &last.values, growth, established));

        // A service that did not last through each run is only judged in the last one.
        let each: Option<Vec<&Series>> = runs
            .iter()
            .map(|run| run.iter().find(|series| series.name == last.name))
            .collect();
        let Some(each) = each else {
            continue;
        };
        let levels: Vec<f64> = each
            .iter()
            .map(|series| median(series.values.clone()))
            .collect();
        if runs.len() >= FEWEST_RUNS {
            // The slopes of the part `part` of `parts` of each run.
            let slopes = |part, parts| -> Vec<f64> {
                let slope = |series: &&Series| {
                    let part = share(series.values.len(), part, parts);
                    median_slope(&series.hours[part.clone()], &series.values[part])
                };
                each.iter().map(slope).collect()
            };
            let established =
                agree(&slopes(0, 1)) && (0..3).all(|third| mean(&slopes(third, 3)) > 0.0);
            let growth = mean(&slopes(0, 1)).min(mean(&slopes(1, 2)));
            figures.push(last.figure(Span::Each, &levels, growth, established));
        }
        if runs.len() >= FEWEST_VALUES {
            let ends: Vec<f64> = each
                .iter()
                .scan(0.0, |end, series| {
                    *end += series.hours.last()?;
                    Some(*end)
                })
                .collect();
            let growth = median_slope(&ends, &levels);
            let established = carries_on(&ends, &levels);
            figures.push(last.figure(Span::Between, &levels, growth, established));
        }
    }
    figures
}

impl Series {
    /// Its figure over `span`, in which it took `values`.
    fn figure(
        &self,
        span: Span,
        values: &[f64],
        growth_per_hour: f64,
        established: bool,
    ) -> Figure {
        let in_72_hours = growth_per_hour * HORIZON_HOURS;
        let too_large = match self.limit {
            Limit::None => growth_per_hour > 0.0,
            Limit::Memory if span == Span::Last => in_72_hours > MEMORY_LEFT_KIB,
            Limit::Memory => in_72_hours > MEMORY_LEFT_KIB / 10.0,
            Limit::Disk { left } => growth_per_hour * HOURS_IN_A_YEAR > left,
            Limit::Twice => in_72_hours > median(values.to_vec()),
        };
        Figure {
            name: self.name.clone(),
            span,
            first: values.first().copied().unwrap_or_default(),
            last: values.last().copied().unwrap_or_default(),
            growth_per_hour,
            established,
            too_large,
        }
    }
}

/// Whether `values` grow by more than chance, and in each third of them.
fn carries_on(times: &[f64], values: &[f64]) -> bool {
    grows(values)
        && (0..3)
            .map(|third| share(values.len(), third, 3))
            .all(|third| median_slope(&times[third.clone()], &values[third]) > 0.0)
}

/// The positions of the part `part` of `parts` of `count` values.
fn share(count: usize, part: usize, parts: usize) -> Range<usize> {
    part * count / parts..(part + 1) * count / parts
}

/// The positions of the earlier and the later of each two of `values`.
fn pairs(values: &[f64]) -> impl Iterator<Item = (usize, usize)> {
    (1..values.len()).flat_map(|later| (0..later).map(move |earlier| (earlier, later)))
}

/// The Mann-Kendall test, with its correction for equal values.
fn grows(values: &[f64]) -> bool {
    let score: f64 = pairs(values)
        .map(|(earlier, later)| match values[later] - values[earlier] {
            change if change > 0.0 => 1.0,
            change if change < 0.0 => -1.0,
            _ => 0.0,
        })
        .sum();
    let spread = |count: f64| count * (count - 1.0) * (2.0 * count + 5.0);
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let equal: f64 = sorted
        .chunk_by(|a, b| a == b)
        .map(|equal| spread(equal.len() as f64))
        .sum();
    let variance = (spread(values.len() as f64) - equal) / 18.0;
    variance > 0.0 && (score - 1.0) / variance.sqrt() >= CERTAINTY
}

/// Whether the mean of independent `slopes` is above zero by more than chance: Student's test, its
/// result brought to standard deviations by the approximation of Wallace (1959).
fn agree(slopes: &[f64]) -> bool {
    let count = slopes.len() as f64;
    let freedom = count - 1.0;
    let mean = mean(slopes);
    let variance = slopes
        .iter()
        .map(|slope| (slope - mean).powi(2))
        .sum::<f64>()
        / freedom;
    if mean <= 0.0 || variance == 0.0 {
        return mean > 0.0;
    }
    let squared = mean.powi(2) * count / variance;
    let deviations = (freedom * (squared / freedom).ln_1p()).sqrt() * (8.0 * freedom + 1.0)
        / (8.0 * freedom + 3.0);
    deviations >= CERTAINTY
}

/// The Theil-Sen estimator, which a few odd values do not move.
fn median_slope(times: &[f64], values: &[f64]) -> f64 {
    let slopes = pairs(values)
        .map(|(earlier, later)| (values[later] - values[earlier]) / (times[later] - times[earlier]))
        .collect();
    median(slopes)
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.get(middle) {
        None => 0.0,
        Some(&value) if values.len() % 2 == 1 => value,
        Some(&value) => f64::midpoint(values[middle - 1], value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUNDS: u64 = 25;
    const SHELL: &str = "/user.slice/bathynomos-shell.service";

    /// A number up to `size` that looks drawn by chance, the same at each run.
    fn noise(round: u64, size: u64) -> u64 {
        round.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23) % size
    }

    /// Five hours in rounds of twelve minutes of a console that uses the same all along.
    fn steady() -> Vec<Sample> {
        (1..=ROUNDS)
            .map(|round| Sample {
                uptime_ms: round * 720_000,
                services: [(
                    SHELL.to_owned(),
                    Service {
                        memory_kib: 250_000 + noise(round, 6_000),
                        files: 60 + noise(round, 3),
                        threads: 20,
                        processes: 1,
                        written_kib: round * 60_000 + noise(round, 9_000),
                    },
                )]
                .into(),
                kernel_kib: 60_000 + noise(round + 7, 900),
                shared_kib: 30_000,
                used_kib: 700_000 + noise(round + 3, 9_000),
                data_kib: 500_000,
                journal_kib: 1_000 * round,
                free_kib: 8_000_000,
                written_kib: round * 90_000 + noise(round, 9_000),
                processor_ms: round * 600_000 + noise(round, 50_000),
                answers_ms: [("start".to_owned(), 9_000 + noise(round, 2_000))].into(),
            })
            .collect()
    }

    fn failure(samples: &[Sample]) -> String {
        Endurance::of(samples)
            .and_then(|endurance| endurance.check())
            .err()
            .map_or_else(String::new, |err| format!("{err:#}"))
    }

    /// Runs one after the other of a steady console, changed by `change` in each round of each.
    fn runs(count: u64, change: impl Fn(u64, u64, &mut Sample)) -> Vec<Sample> {
        (0..count)
            .flat_map(|run| {
                let mut samples = steady();
                for (round, sample) in (1..).zip(&mut samples) {
                    shell(sample).memory_kib = 250_000 + noise(100 * run + round, 6_000);
                    change(run, round, sample);
                }
                samples
            })
            .collect()
    }

    /// The failure of a steady console, changed by `change` in each round.
    fn failure_with(change: impl Fn(u64, &mut Sample)) -> String {
        let mut samples = steady();
        for (round, sample) in (1..).zip(&mut samples) {
            change(round, sample);
        }
        failure(&samples)
    }

    fn shell(sample: &mut Sample) -> &mut Service {
        sample.services.entry(SHELL.to_owned()).or_default()
    }

    #[test]
    fn a_console_that_uses_the_same_passes() {
        assert_eq!(failure(&steady()), "");
    }

    #[test]
    fn a_leak_that_leaves_a_game_no_memory_fails_in_one_run() {
        let failure = failure_with(|round, sample| shell(sample).memory_kib += 1_100 * round);
        assert!(
            failure.contains(&format!("memory (KiB) of {SHELL}")),
            "{failure}"
        );
    }

    #[test]
    fn memory_that_grows_too_little_to_matter_is_only_told() -> Result<()> {
        let mut samples = steady();
        for (round, sample) in (1..).zip(&mut samples) {
            sample.shared_kib += 10 * round;
        }
        let endurance = Endurance::of(&samples)?;
        endurance.check()?;
        assert!(
            endurance.to_string().contains("\ngrows: memory of files"),
            "{endurance}"
        );
        Ok(())
    }

    #[test]
    fn caches_that_fill_in_the_first_hour_pass() {
        let failure = failure_with(|round, sample| {
            shell(sample).memory_kib += 20_000 * round.min(5);
        });
        assert_eq!(failure, "");
    }

    #[test]
    fn a_file_left_open_now_and_then_fails() {
        let failure = failure_with(|round, sample| {
            shell(sample).files = 60 + round / 3;
        });
        assert!(failure.contains("open files"), "{failure}");
    }

    #[test]
    fn processes_left_behind_fail_though_each_has_a_name_of_its_own() {
        let failure = failure_with(|round, sample| {
            for left in 0..round {
                let name = format!("/user.slice/bathynomos-game-{left}.service");
                sample.services.insert(
                    name,
                    Service {
                        processes: 1,
                        ..Service::default()
                    },
                );
            }
        });
        assert!(failure.contains("processes of all programs"), "{failure}");
    }

    #[test]
    fn a_file_opened_once_or_twice_for_good_passes() {
        for first in 1..=ROUNDS {
            for second in first..=ROUNDS {
                let failure = failure_with(|round, sample| {
                    shell(sample).files =
                        60 + u64::from(round >= first) + u64::from(round >= second);
                });
                assert_eq!(failure, "", "opened in rounds {first} and {second}");
            }
        }
    }

    /// 100 MiB in 72 hours.
    #[test]
    fn a_leak_too_slow_for_one_run_fails_in_fifteen() {
        let leak = |_, round, sample: &mut Sample| shell(sample).memory_kib += 280 * round;
        assert_eq!(failure(&runs(1, leak)), "");
        let failure = failure(&runs(15, leak));
        assert!(
            failure.contains(&format!("memory (KiB) of {SHELL} in each run")),
            "{failure}"
        );
    }

    #[test]
    fn what_every_start_does_once_passes() {
        for steps in [&[14][..], &[8, 14], &[7, 12], &[6, 10, 14], &[12, 20]] {
            for count in [FEWEST_RUNS as u64, 15] {
                let samples = runs(count, |_, round, sample| {
                    let opened = steps.iter().filter(|&&step| round >= step).count();
                    shell(sample).files = 60 + opened as u64;
                });
                assert_eq!(failure(&samples), "", "{steps:?} in {count} runs");
            }
        }
    }

    #[test]
    fn a_cache_that_fills_in_two_hours_of_every_run_passes() {
        let samples = runs(15, |_, round, sample| {
            shell(sample).memory_kib += 2_000 * round.min(10);
        });
        assert_eq!(failure(&samples), "");
    }

    #[test]
    fn a_step_late_in_every_run_passes_over_a_slight_drift() {
        let samples = runs(15, |_, round, sample| {
            shell(sample).memory_kib = 130_000 + round + if round >= 24 { 1_000 } else { 0 };
        });
        assert_eq!(failure(&samples), "");
    }

    #[test]
    fn a_file_left_open_in_each_run_fails_in_five() {
        let samples = runs(FEWEST_RUNS as u64, |_, round, sample| {
            shell(sample).files = 60 + round / 3;
        });
        assert!(failure(&samples).contains("in each run"));
    }

    #[test]
    fn what_each_start_leaves_on_the_disk_fails() {
        let left = |run, _, sample: &mut Sample| sample.data_kib += 300_000 * run;
        assert_eq!(failure(&runs(9, left)), "");
        let failure = failure(&runs(15, left));
        assert!(
            failure.contains("disk without the journal (KiB) from one run to the next"),
            "{failure}"
        );
    }

    #[test]
    fn a_console_that_uses_the_same_passes_run_after_run() -> Result<()> {
        let endurance = Endurance::of(&runs(15, |_, _, _| {}))?;
        endurance.check()?;
        assert_eq!(endurance.runs, 15);
        assert!(
            endurance
                .to_string()
                .starts_with("375 rounds in 75.0 hours")
        );
        Ok(())
    }

    #[test]
    fn slopes_agree_when_their_mean_stands_out() {
        // The bound of Student's test for one chance in 20,000 is 5.2 with 15 values.
        let around =
            |mean: f64| -> Vec<f64> { (0..15).map(|run| mean + f64::from(run % 3 - 1)).collect() };
        assert!(agree(&around(1.2)));
        assert!(!agree(&around(1.0)));
        assert!(agree(&[2.0; FEWEST_RUNS]));
        assert!(!agree(&[0.0; FEWEST_RUNS]));
        assert!(!agree(&[-2.0; FEWEST_RUNS]));
    }

    #[test]
    fn lengths_after_which_nothing_can_be_told_are_refused() {
        let check = |minutes: u64| check_length(Duration::from_secs(minutes * 60)).is_ok();
        assert!(check(1) && check(45) && check(210) && check(300));
        assert!(!check(46) && !check(120) && !check(209));
    }

    #[test]
    fn a_disk_full_within_a_year_fails() {
        let grown = |kib| failure_with(move |round, sample| sample.data_kib += kib * round);
        assert_eq!(grown(100), "");
        assert!(grown(400).contains("disk without the journal"));
    }

    #[test]
    fn a_console_that_slows_down_fails() {
        let failure = failure_with(|round, sample| {
            sample.answers_ms = [("start".to_owned(), 9_000 + 100 * round)].into();
        });
        assert!(failure.contains("time to answer: start"), "{failure}");
    }

    #[test]
    fn a_run_within_its_first_hour_tells_nothing_and_a_short_one_is_refused() -> Result<()> {
        let samples = steady();
        let endurance = Endurance::of(&samples[..4])?;
        endurance.check()?;
        assert!(
            endurance
                .to_string()
                .ends_with("too short to tell what grows")
        );
        assert!(failure(&samples[..10]).contains("cannot tell growth from chance"));
        assert!(failure(&[]).contains("no round was played"));
        Ok(())
    }

    #[test]
    fn the_fewest_values_are_enough_and_one_less_is_not() {
        let rising: Vec<f64> = (0..FEWEST_VALUES as u32).map(f64::from).collect();
        assert!(carries_on(&rising, &rising));
        assert!(!grows(&rising[1..]));
        assert!(!grows(&[1.0; FEWEST_VALUES]));
    }
}
