//! The level of an app that goes on behind other programs, below the volume,
//! and whether it is heard
//! (`docs/adr/0062-music-behind-a-game.md`, "Quick access").
//!
//! The app is a systemd unit: the server knows the process of each of its
//! clients, and the kernel the unit of that process. The level is the `volume` of
//! the streams of those clients, which multiplies that of their channels. A
//! program may set it for its own streams, so each change of it is undone.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use pipewire as pw;
use pw::node::{Node, NodeListener, NodeState};
use pw::spa;
use pw::spa::utils::dict::DictRef;
use spa::param::ParamType;
use spa::pod::{Object, Pod, Property, Value};
use tracing::error;

use super::{Bound, bytes, linear, value};
use crate::state::MusicSound;

/// A gain within this of another is the same.
const GAIN_STEP: f32 = 1e-4;

pub(super) struct Music {
    /// Where the kernel tells of the processes.
    processes: PathBuf,
    app: Option<MusicSound>,
    /// The process of each client.
    clients: HashMap<u32, i32>,
    streams: HashMap<u32, Stream>,
}

pub(super) struct Stream {
    pub(super) node: Bound<Node, NodeListener>,
    pub(super) client: Option<u32>,
    pub(super) runs: bool,
    /// Its `volume`, once told.
    pub(super) gain: Option<f32>,
}

impl Music {
    pub(super) fn new(processes: PathBuf) -> Self {
        Self {
            processes,
            app: None,
            clients: HashMap::new(),
            streams: HashMap::new(),
        }
    }

    pub(super) fn follow(&mut self, app: Option<MusicSound>) {
        self.app = app;
        for stream in self.streams.values() {
            self.level(stream);
        }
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
        if let Some(stream) = self.streams.get(&id) {
            self.level(stream);
        }
    }

    pub(super) fn remove(&mut self, id: u32) {
        self.clients.remove(&id);
        self.streams.remove(&id);
    }

    pub(super) fn clear(&mut self) {
        self.clients.clear();
        self.streams.clear();
    }

    /// Whether a stream of the app runs.
    pub(super) fn is_heard(&self) -> bool {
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

    /// Gives `stream` the level of the app, if it is one of its own and has
    /// another.
    fn level(&self, stream: &Stream) {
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

fn gain_object(gain: f32) -> Object {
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
