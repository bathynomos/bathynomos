//! `bathynomos_controller_v1` and `bathynomos_controller_input_v1`: the controllers
//! the shell is told of, their player numbers and the raw input of one of
//! them (ADR 0023).

use std::time::Duration;

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::wayland_server::backend::ClientId;
use smithay::reexports::wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};

use crate::input::controllers::{ConnectionType, ControllerId, Delta};
use crate::input::inputplumber::Event;
use crate::input::raw::{Axis, Button, RawEvent};
use crate::protocols::bathynomos_shell::bathynomos_controller_input_v1::{
    self, BathynomosControllerInputV1,
};
use crate::protocols::bathynomos_shell::bathynomos_controller_v1::{self, BathynomosControllerV1};
use crate::protocols::bathynomos_shell::bathynomos_shell_v1::{self, BathynomosShellV1};
use crate::shell_protocol::{protocol_labels, protocol_place};
use crate::state::{Bathynomos, State};

const VERSION: u32 = 1;

/// How long InputPlumber may take to come back with the controllers, as the
/// shell counts it too (ADR 0023).
const INTERRUPTION: Duration = Duration::from_secs(20);

/// The controller a `bathynomos_controller_v1` object stands for.
#[derive(Debug, Clone, Copy)]
pub struct ControllerData {
    id: ControllerId,
}

/// The raw input stream of one controller, while it exists.
#[derive(Debug)]
pub struct InputStream {
    /// Tells the stream from earlier ones in the bridge's events.
    id: u64,
    controller: ControllerId,
    object: BathynomosControllerInputV1,
}

impl Bathynomos {
    /// Tells the shell, on bind, of every controller in player order, then
    /// that they are consistent.
    pub fn bind_controllers(&mut self, shell: &BathynomosShellV1) {
        let listing: Vec<_> = self.controllers.listing().collect();
        for (id, number) in listing {
            if let Some(controller) = self.create_controller(shell, id) {
                controller.player(number);
                if self.controllers.active() == Some(id) {
                    controller.active();
                }
            }
        }
        shell.controllers_done();
    }

    /// Takes what the bridge reports.
    pub fn bridge_event(&mut self, event: Event) {
        match event {
            Event::Interrupted => {
                self.controllers.interrupted();
                self.time_interruption();
                if let Some(shell) = &self.shell {
                    shell.controllers_interrupted();
                }
            }
            Event::Controllers { removed, added } => {
                let deltas = self.controllers.update(&removed, added);
                self.apply(deltas);
                if let Some(expected) = self.controllers.expected_appearance().cloned() {
                    self.hint_for(&expected);
                }
            }
            Event::Vibration { device, available } => {
                let deltas = self.controllers.set_vibrates(&device, available);
                self.apply(deltas);
            }
            Event::Labels { device, labels } => {
                let deltas = self.controllers.set_labels(&device, labels);
                if deltas.is_empty() {
                    return;
                }
                self.apply(deltas);
                let hinted = self.controllers.active_appearance();
                if let Some(appearance) = hinted
                    .or_else(|| self.controllers.expected_appearance())
                    .cloned()
                {
                    self.hint_for(&appearance);
                }
            }
            Event::Input(event) => {
                self.shell_input(event.input, event.source);
                self.player_active();
            }
            Event::Raw {
                stream,
                event,
                time_ms,
            } => self.send_raw_input(stream, event, time_ms),
            Event::InputFailed { stream } => {
                if self
                    .input_stream
                    .as_ref()
                    .is_some_and(|current| current.id == stream)
                {
                    self.end_input(true);
                }
            }
            Event::OrderFailed => self.controllers.order_failed(),
            Event::Synced(shell) => shell.input_synced(),
        }
    }

    /// Has the places of the controllers forgotten once InputPlumber had the
    /// time to come back, counted from its last interruption.
    fn time_interruption(&mut self) {
        if let Some(previous) = self.interruption_timer.take() {
            self.loop_handle.remove(previous);
        }
        let timer = Timer::from_duration(INTERRUPTION);
        self.interruption_timer = self
            .loop_handle
            .insert_source(timer, |_, _, state| {
                state.bathynomos.interruption_timer = None;
                state.bathynomos.controllers.interruption_over();
                TimeoutAction::Drop
            })
            .inspect_err(|error| tracing::error!(%error, "cannot time an interruption"))
            .ok();
    }

    /// The shell chose who is player 1, 2 and so on.
    pub fn set_player_order(&mut self, ids: &[ControllerId]) {
        let deltas = self.controllers.set_order(ids);
        self.apply(deltas);
    }

    /// The set of connected games changed. A game's input must never be the
    /// shell's, so a raw input stream ends when one connects.
    pub fn games_changed(&mut self) {
        let deltas = self.controllers.games_changed(self.games.len());
        self.apply(deltas);
        if !self.games.is_empty() {
            self.end_input(true);
        }
    }

    /// The input of the controller at `device` reached the shell: the shell
    /// is told which controller it is, if it is another one than before.
    pub fn controller_used(&mut self, device: &str) -> Option<ControllerId> {
        if let Some(delta) = self.controllers.activate(device) {
            self.apply(vec![delta]);
        }
        self.controllers.id_of(device)
    }

    /// Carries out the changes the registry reports.
    fn apply(&mut self, deltas: Vec<Delta>) {
        for delta in deltas {
            match delta {
                Delta::Added(id) => {
                    if let Some(info) = self.controllers.info(id) {
                        tracing::info!(id, name = %info.name, "controller registered");
                    }
                    if let Some(shell) = self.shell.clone() {
                        self.create_controller(&shell, id);
                    }
                }
                Delta::Removed(id) => {
                    tracing::info!(id, "controller removed");
                    if let Some(controller) = self.controller_objects.get(&id) {
                        controller.removed();
                    }
                    if self
                        .input_stream
                        .as_ref()
                        .is_some_and(|stream| stream.controller == id)
                    {
                        self.end_input(true);
                    }
                }
                Delta::Player { id, number } => {
                    if let Some(controller) = self.controller_objects.get(&id) {
                        controller.player(number);
                    }
                }
                Delta::Vibration(id) => {
                    if let Some(info) = self.controllers.info(id)
                        && let Some(controller) = self.controller_objects.get(&id)
                    {
                        controller.vibration(info.vibrates.into());
                    }
                }
                Delta::Labels(id) => {
                    if let Some(info) = self.controllers.info(id)
                        && let Some(controller) = self.controller_objects.get(&id)
                    {
                        controller.button_labels(protocol_labels(info.appearance.labels));
                    }
                }
                Delta::Active(id) => {
                    if let Some(controller) = self.controller_objects.get(&id) {
                        controller.active();
                    }
                }
                Delta::Done => {
                    if let Some(shell) = &self.shell {
                        shell.controllers_done();
                    }
                }
                Delta::WriteOrder(paths) => self.inputplumber.set_order(paths),
            }
        }
    }

    /// Creates the object of controller `id` for `shell` and sends its
    /// name, connection, device, model, labels and motors.
    fn create_controller(
        &mut self,
        shell: &BathynomosShellV1,
        id: ControllerId,
    ) -> Option<BathynomosControllerV1> {
        let info = self.controllers.info(id)?;
        let client = shell.client()?;
        let controller = client
            .create_resource::<BathynomosControllerV1, _, State>(
                &self.display_handle,
                shell.version().min(VERSION),
                ControllerData { id },
            )
            .inspect_err(|error| tracing::warn!(%error, "cannot create a controller object"))
            .ok()?;
        shell.controller(&controller, id);
        controller.name(info.name.clone());
        controller.connection(protocol_connection(info.connection));
        controller.device(info.syspath.clone());
        controller.model(info.model.clone());
        controller.button_labels(protocol_labels(info.appearance.labels));
        if info.vibrates {
            controller.vibration(1);
        }
        self.controller_objects.insert(id, controller.clone());
        Some(controller)
    }

    /// The shell asked for the raw input of controller `id`.
    fn start_input(
        &mut self,
        controller: &BathynomosControllerV1,
        id: ControllerId,
        input: BathynomosControllerInputV1,
    ) {
        if self.input_stream.is_some() {
            controller.post_error(
                bathynomos_controller_v1::Error::InputActive,
                "a bathynomos_controller_input_v1 object already exists",
            );
            return;
        }
        let (device, labels) = match self.controllers.info(id) {
            Some(info) if self.shell.is_some() && self.games.is_empty() => {
                (info.path.clone(), info.appearance.labels)
            }
            _ => {
                input.ended();
                return;
            }
        };
        input.confirm_button(protocol_place(self.confirm.place(labels)));
        let stream = self.next_input_stream;
        self.next_input_stream += 1;
        self.controllers.stream_started();
        self.inputplumber.start_input(device, stream);
        self.input_stream = Some(InputStream {
            id: stream,
            controller: id,
            object: input,
        });
    }

    /// The shell asked for controller `id` to vibrate. The motors are a game's
    /// while one is connected.
    fn vibrate(&mut self, id: ControllerId) {
        if self.games.is_empty()
            && let Some(info) = self.controllers.info(id)
        {
            self.inputplumber.vibrate(info.path.clone());
        }
    }

    /// Ends the raw input stream, telling the shell if `notify`; the
    /// controller sends actions again, and writes of the order that waited
    /// for the stream follow.
    pub fn end_input(&mut self, notify: bool) {
        let Some(stream) = self.input_stream.take() else {
            return;
        };
        if notify {
            stream.object.ended();
        }
        self.inputplumber.stop_input();
        let deltas = self.controllers.stream_ended();
        self.apply(deltas);
    }

    fn send_raw_input(&self, stream: u64, event: RawEvent, time_ms: u32) {
        let Some(input) = self
            .input_stream
            .as_ref()
            .filter(|current| current.id == stream)
            .map(|stream| &stream.object)
        else {
            return;
        };
        match event {
            RawEvent::Button { button, pressed } => {
                let state = if pressed {
                    bathynomos_shell_v1::State::Pressed
                } else {
                    bathynomos_shell_v1::State::Released
                };
                input.button(protocol_button(button), state, time_ms);
            }
            RawEvent::Axis { axis, value } => {
                input.axis(protocol_axis(axis), value, time_ms);
            }
        }
    }
}

impl Dispatch<BathynomosControllerV1, ControllerData> for State {
    fn request(
        state: &mut Self,
        _client: &Client,
        controller: &BathynomosControllerV1,
        request: bathynomos_controller_v1::Request,
        data: &ControllerData,
        _handle: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            bathynomos_controller_v1::Request::Destroy => {}
            bathynomos_controller_v1::Request::StartInput { input } => {
                let input = data_init.init(input, ());
                state.bathynomos.start_input(controller, data.id, input);
            }
            bathynomos_controller_v1::Request::Vibrate => state.bathynomos.vibrate(data.id),
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        controller: &BathynomosControllerV1,
        data: &ControllerData,
    ) {
        if state.bathynomos.controller_objects.get(&data.id) == Some(controller) {
            state.bathynomos.controller_objects.remove(&data.id);
        }
    }
}

impl Dispatch<BathynomosControllerInputV1, ()> for State {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _input: &BathynomosControllerInputV1,
        request: bathynomos_controller_input_v1::Request,
        _data: &(),
        _handle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            bathynomos_controller_input_v1::Request::Destroy => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        input: &BathynomosControllerInputV1,
        _data: &(),
    ) {
        if state
            .bathynomos
            .input_stream
            .as_ref()
            .is_some_and(|stream| stream.object == *input)
        {
            state.bathynomos.end_input(false);
        }
    }
}

fn protocol_connection(connection: ConnectionType) -> bathynomos_controller_v1::ConnectionType {
    match connection {
        ConnectionType::Unknown => bathynomos_controller_v1::ConnectionType::Unknown,
        ConnectionType::BuiltIn => bathynomos_controller_v1::ConnectionType::BuiltIn,
        ConnectionType::Usb => bathynomos_controller_v1::ConnectionType::Usb,
        ConnectionType::Bluetooth => bathynomos_controller_v1::ConnectionType::Bluetooth,
    }
}

fn protocol_button(button: Button) -> bathynomos_controller_input_v1::Button {
    use bathynomos_controller_input_v1::Button as Protocol;
    match button {
        Button::South => Protocol::South,
        Button::East => Protocol::East,
        Button::North => Protocol::North,
        Button::West => Protocol::West,
        Button::L1 => Protocol::L1,
        Button::R1 => Protocol::R1,
        Button::L3 => Protocol::L3,
        Button::R3 => Protocol::R3,
        Button::Select => Protocol::Select,
        Button::Start => Protocol::Start,
        Button::DpadUp => Protocol::DpadUp,
        Button::DpadDown => Protocol::DpadDown,
        Button::DpadLeft => Protocol::DpadLeft,
        Button::DpadRight => Protocol::DpadRight,
    }
}

fn protocol_axis(axis: Axis) -> bathynomos_controller_input_v1::Axis {
    use bathynomos_controller_input_v1::Axis as Protocol;
    match axis {
        Axis::LeftX => Protocol::LeftX,
        Axis::LeftY => Protocol::LeftY,
        Axis::RightX => Protocol::RightX,
        Axis::RightY => Protocol::RightY,
        Axis::L2 => Protocol::L2,
        Axis::R2 => Protocol::R2,
    }
}
