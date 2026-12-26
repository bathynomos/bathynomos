//! The level of an app that goes on behind other programs, below the volume,
//! and whether it is heard
//! (`docs/adr/0062-music-behind-a-game.md`, "Quick access").
//!
//! The app is a systemd unit: the server knows the process of each of its
//! clients, and the kernel the unit of that process. The level is the `volume` of
//! the streams of those clients, which multiplies that of their channels. A
//! program may set it for its own streams, so each change of it is undone. It may
//! also change it, or start and stop its streams, without end: what follows from
//! that is done at once, then no more than once per [`INTERVAL`].

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use pipewire as pw;
use pw::node::{Node, NodeListener, NodeState};
use pw::spa;
use pw::spa::utils::dict::DictRef;
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};
use spa::param::ParamType;
use spa::pod::{Object, Pod, Property, Value};
use tracing::error;

use super::{Bound, bytes, linear, value};
use crate::state::MusicSound;

/// A gain within this of another is the same.
const GAIN_STEP: f32 = 1e-4;
/// Between two changes of the level of a stream, and between two reports of whether
/// the app is heard.
const INTERVAL: Duration = Duration::from_millis(100);

pub(super) struct Music {
    /// Where the kernel tells of the processes.
    processes: PathBuf,
    app: Option<MusicSound>,
    /// The process of each client.
    clients: HashMap<u32, i32>,
    streams: HashMap<u32, Stream>,
    /// Whether the app is heard, as it was reported last.
    heard: bool,
    /// Whether that waits for the end of the interval to be reported again.
    report_waits: bool,
    interval: Interval,
}

/// Runs from the first thing that has to wait for its end.
struct Interval {
    timer: Rc<OwnedFd>,
    runs: bool,
}

impl Interval {
    fn new() -> io::Result<Self> {
        let flags = TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC;
        let timer = timerfd_create(TimerfdClockId::Monotonic, flags)?;
        Ok(Self {
            timer: Rc::new(timer),
            runs: false,
        })
    }

    /// Returns whether it runs.
    fn start(&mut self) -> bool {
        if !self.runs {
            let once = Itimerspec {
                it_interval: Timespec::default(),
                it_value: Timespec {
                    tv_sec: 0,
                    tv_nsec: i64::from(INTERVAL.subsec_nanos()),
                },
            };
            match timerfd_settime(&*self.timer, TimerfdTimerFlags::empty(), &once) {
                Ok(_) => self.runs = true,
                Err(error) => error!(%error, "cannot wait to follow the music"),
            }
        }
        self.runs
    }

    fn end(&mut self) {
        // The timer is ready again once it runs out anew.
        let _ = rustix::io::read(&*self.timer, &mut [0; 8]);
        self.runs = false;
    }
}

pub(super) struct Stream {
    node: Bound<Node, NodeListener>,
    client: Option<u32>,
    pub(super) runs: bool,
    /// Its `volume`, once told.
    pub(super) gain: Option<f32>,
    /// Whether its level waits for the end of the interval to be changed again.
    level_waits: bool,
}

impl Stream {
    pub(super) fn new(node: Bound<Node, NodeListener>, client: Option<u32>) -> Self {
        Self {
            node,
            client,
            runs: false,
            gain: None,
            level_waits: false,
        }
    }
}

impl Music {
    pub(super) fn new(processes: PathBuf) -> io::Result<Self> {
        Ok(Self {
            processes,
            app: None,
            clients: HashMap::new(),
            streams: HashMap::new(),
            heard: false,
            report_waits: false,
            interval: Interval::new()?,
        })
    }

    pub(super) fn follow(&mut self, app: Option<MusicSound>) {
        self.app = app;
        self.level_all();
    }

    /// What [`Music::interval_ended`] is to be called for, once it is ready to be
    /// read.
    pub(super) fn timer(&self) -> Rc<OwnedFd> {
        Rc::clone(&self.interval.timer)
    }

    /// Does what waited.
    pub(super) fn interval_ended(&mut self) {
        self.interval.end();
        self.report_waits = false;
        self.level_all();
    }

    /// Follows the client `id`, if its properties tell its process.
    pub(super) fn add_client(&mut self, id: u32, props: &DictRef) {
        let process = props
            .get(*pw::keys::SEC_PID)
            .and_then(|pid| pid.parse().ok());
        if let Some(process) = process {
            self.clients.insert(id, process);
        }
    }

    pub(super) fn add_stream(&mut self, id: u32, stream: Stream) {
        self.streams.insert(id, stream);
    }

    pub(super) fn update_stream(&mut self, id: u32, change: impl FnOnce(&mut Stream)) {
        if let Some(stream) = self.streams.get_mut(&id) {
            change(stream);
        }
        self.level(id);
    }

    pub(super) fn remove(&mut self, id: u32) {
        self.clients.remove(&id);
        self.streams.remove(&id);
    }

    pub(super) fn clear(&mut self) {
        self.clients.clear();
        self.streams.clear();
        self.report_waits = false;
    }

    /// Whether the app is heard, if that is to be reported now.
    pub(super) fn report(&mut self) -> Option<bool> {
        if self.report_waits {
            return None;
        }
        let heard = self.is_heard();
        if heard == self.heard {
            return None;
        }
        self.heard = heard;
        self.report_waits = self.interval.start();
        Some(heard)
    }

    /// Whether a stream of the app runs.
    fn is_heard(&self) -> bool {
        self.app.as_ref().is_some_and(|app| {
            self.streams
                .values()
                .any(|stream| stream.runs && self.is_of(stream, &app.unit))
        })
    }

    fn is_of(&self, stream: &Stream, unit: &str) -> bool {
        let process = stream.client.and_then(|client| self.clients.get(&client));
        let cgroup = process.and_then(|process| {
            fs::read_to_string(self.processes.join(process.to_string()).join("cgroup")).ok()
        });
        cgroup.is_some_and(|cgroup| is_in(&cgroup, unit))
    }

    fn level_all(&mut self) {
        for id in self.streams.keys().copied().collect::<Vec<_>>() {
            if let Some(stream) = self.streams.get_mut(&id) {
                stream.level_waits = false;
            }
            self.level(id);
        }
    }

    /// Gives the stream `id` the level of the app, if it is one of its own and has
    /// another.
    fn level(&mut self, id: u32) {
        let Some(stream) = self.streams.get(&id).filter(|stream| !stream.level_waits) else {
            return;
        };
        let Some((app, gain)) = self.app.as_ref().zip(stream.gain) else {
            return;
        };
        let wanted = linear(app.level);
        if (gain - wanted).abs() < GAIN_STEP || !self.is_of(stream, &app.unit) {
            return;
        }
        match bytes(gain_object(wanted)) {
            Ok(bytes) => {
                if let Some(pod) = Pod::from_bytes(&bytes) {
                    stream.node.proxy.set_param(ParamType::Props, 0, pod);
                }
            }
            Err(error) => error!(%error, "cannot change the level of the music"),
        }
        let waits = self.interval.start();
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.level_waits = waits;
        }
    }
}

pub(super) fn runs(state: NodeState<'_>) -> bool {
    matches!(state, NodeState::Running)
}

/// Whether the process whose `/proc/<pid>/cgroup` reads `cgroup` is in `unit`.
fn is_in(cgroup: &str, unit: &str) -> bool {
    cgroup
        .lines()
        .filter_map(|line| line.strip_prefix("0::"))
        .any(|path| path.split('/').any(|part| part == unit))
}

/// The `volume` in a `Props` object.
pub(super) fn gain_of(props: &Object) -> Option<f32> {
    match value(props, spa::sys::SPA_PROP_volume) {
        Some(Value::Float(gain)) => Some(*gain),
        _ => None,
    }
}

pub(super) fn gain_object(gain: f32) -> Object {
    Object {
        type_: spa::sys::SPA_TYPE_OBJECT_Props,
        id: ParamType::Props.as_raw(),
        properties: vec![Property::new(spa::sys::SPA_PROP_volume, Value::Float(gain))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_in_its_unit_and_in_no_other() {
        let unit = "hearth-game-background-1.service";
        let process = format!("0::/user.slice/app.slice/{unit}/game\n");
        assert!(is_in(&process, unit));
        assert!(!is_in(&process, "hearth-game-background-1"));
        assert!(!is_in(&process, "hearth-game-background-12.service"));
        assert!(!is_in("0::/\n", unit));
    }
}
