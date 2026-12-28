//! The shell's part in the scenarios: games connect through a security
//! context it creates, and are shown when it makes them the foreground
//! (`protocols/wayland/bathynomos-shell-v1.xml`).

use std::os::fd::AsFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::backend::WaylandError;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::wp::security_context::v1::client::{
    wp_security_context_manager_v1, wp_security_context_v1,
};

use super::harness::TIMEOUT;

#[allow(
    missing_docs,
    non_upper_case_globals,
    non_camel_case_types,
    clippy::all
)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("../../protocols/wayland/bathynomos-shell-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("../../protocols/wayland/bathynomos-shell-v1.xml");
}

pub use self::protocol::bathynomos_shell_v1::ScreenLayout;
use self::protocol::{bathynomos_controller_v1, bathynomos_display_v1, bathynomos_shell_v1};

/// The sandbox engine of game security contexts.
const SANDBOX_ENGINE: &str = "org.bathynomos";

#[derive(Default)]
struct State {
    /// The instance id of the last foreground event; empty for home.
    foreground: Option<String>,
    displays: Vec<Display>,
}

struct Display {
    proxy: bathynomos_display_v1::BathynomosDisplayV1,
    id: u32,
    /// The connector, once the compositor said.
    connector: Option<String>,
}

impl State {
    fn display_on(&self, connector: &str) -> Option<&Display> {
        self.displays
            .iter()
            .find(|display| display.connector.as_deref() == Some(connector))
    }
}

/// A connection to the compositor as the shell.
pub struct Shell {
    connection: Connection,
    queue: EventQueue<State>,
    globals: GlobalList,
    shell: bathynomos_shell_v1::BathynomosShellV1,
    state: State,
}

/// A game security context: games connect to its socket, and the
/// compositor stops listening on it when it is dropped.
pub struct GameSocket {
    path: PathBuf,
    _listener: UnixListener,
    _close: UnixStream,
}

impl GameSocket {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Shell {
    pub fn connect(socket: &Path) -> anyhow::Result<Shell> {
        let stream = UnixStream::connect(socket)
            .with_context(|| format!("cannot connect to {}", socket.display()))?;
        let connection = Connection::from_socket(stream)?;
        let (globals, queue) = registry_queue_init::<State>(&connection)?;
        let shell: bathynomos_shell_v1::BathynomosShellV1 =
            globals.bind(&queue.handle(), 1..=1, ())?;
        shell.take_output_policy();
        let mut shell = Shell {
            connection,
            queue,
            globals,
            shell,
            state: State::default(),
        };
        shell.wait("the first foreground event", |state| {
            state.foreground.is_some()
        })?;
        Ok(shell)
    }

    /// Lets games connect at `path` with instance id `instance_id`.
    pub fn create_game_socket(
        &mut self,
        path: &Path,
        instance_id: &str,
    ) -> anyhow::Result<GameSocket> {
        let qh = self.queue.handle();
        let manager: wp_security_context_manager_v1::WpSecurityContextManagerV1 =
            self.globals.bind(&qh, 1..=1, ())?;
        let listener = UnixListener::bind(path)?;
        let (close, close_peer) = UnixStream::pair()?;
        let context = manager.create_listener(listener.as_fd(), close_peer.as_fd(), &qh, ());
        context.set_sandbox_engine(SANDBOX_ENGINE.to_owned());
        context.set_instance_id(instance_id.to_owned());
        context.commit();
        context.destroy();
        manager.destroy();
        self.connection.flush()?;
        Ok(GameSocket {
            path: path.to_owned(),
            _listener: listener,
            _close: close,
        })
    }

    /// Makes the game `instance_id` the foreground and waits until it is.
    pub fn show_game(&mut self, instance_id: &str) -> anyhow::Result<()> {
        self.ask_to_show_game(instance_id)?;
        self.wait(&format!("{instance_id} in the foreground"), |state| {
            state.foreground.as_deref() == Some(instance_id)
        })
    }

    /// Makes the game `instance_id` the foreground, if it is still there.
    pub fn ask_to_show_game(&self, instance_id: &str) -> anyhow::Result<()> {
        self.shell.show_game(instance_id.to_owned());
        self.connection.flush()?;
        Ok(())
    }

    /// Waits until the compositor has announced the display on `connector`.
    pub fn wait_display(&mut self, connector: &str) -> anyhow::Result<()> {
        // One that was there before may be gone.
        self.queue.roundtrip(&mut self.state)?;
        self.wait(&format!("the display on {connector}"), |state| {
            state.display_on(connector).is_some()
        })
    }

    /// Makes the display on this connector the primary output, which is
    /// where the compositor places the game's screen 0, once it is known. The
    /// others stay enabled.
    pub fn set_primary_output(&mut self, connector: &str) -> anyhow::Result<()> {
        self.wait_display(connector)?;
        let primary = self
            .state
            .display_on(connector)
            .context("the display is gone")?
            .id;
        let enabled = self
            .state
            .displays
            .iter()
            .flat_map(|display| display.id.to_ne_bytes())
            .collect();
        self.shell.configure_outputs(1, enabled, primary);
        self.connection.flush()?;
        Ok(())
    }

    /// Arranges the screens of the game `instance_id`: `first_together` is
    /// first on one output, `first_apart` on the primary output of several.
    pub fn set_game_screens(
        &self,
        instance_id: &str,
        layout: ScreenLayout,
        first_together: u32,
        first_apart: u32,
    ) -> anyhow::Result<()> {
        self.shell
            .set_game_screens(instance_id.to_owned(), layout, first_together, first_apart);
        self.connection.flush()?;
        Ok(())
    }

    fn wait(&mut self, what: &str, done: impl Fn(&State) -> bool) -> anyhow::Result<()> {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            if done(&self.state) {
                return Ok(());
            }
            self.connection.flush()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            ensure!(
                !remaining.is_zero(),
                "{what} did not happen within {TIMEOUT:?}"
            );
            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };
            let fd = guard.connection_fd();
            let mut fds = [PollFd::new(&fd, PollFlags::IN | PollFlags::ERR)];
            let timeout = Timespec {
                tv_sec: remaining.as_secs().try_into()?,
                tv_nsec: remaining.subsec_nanos().into(),
            };
            if poll(&mut fds, Some(&timeout))? > 0 {
                match guard.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
}

impl Dispatch<bathynomos_shell_v1::BathynomosShellV1, ()> for State {
    fn event(
        state: &mut State,
        _: &bathynomos_shell_v1::BathynomosShellV1,
        event: bathynomos_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            bathynomos_shell_v1::Event::Foreground { instance_id } => {
                state.foreground = Some(instance_id);
            }
            bathynomos_shell_v1::Event::Display { display, id } => state.displays.push(Display {
                proxy: display,
                id,
                connector: None,
            }),
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, bathynomos_shell_v1::BathynomosShellV1, [
        bathynomos_shell_v1::EVT_DISPLAY_OPCODE => (bathynomos_display_v1::BathynomosDisplayV1, ()),
        bathynomos_shell_v1::EVT_CONTROLLER_OPCODE => (bathynomos_controller_v1::BathynomosControllerV1, ()),
    ]);
}

impl Dispatch<bathynomos_controller_v1::BathynomosControllerV1, ()> for State {
    fn event(
        _: &mut State,
        _: &bathynomos_controller_v1::BathynomosControllerV1,
        _: bathynomos_controller_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

impl Dispatch<bathynomos_display_v1::BathynomosDisplayV1, ()> for State {
    fn event(
        state: &mut State,
        object: &bathynomos_display_v1::BathynomosDisplayV1,
        event: bathynomos_display_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            bathynomos_display_v1::Event::Connector { name, .. } => {
                if let Some(display) = state.displays.iter_mut().find(|d| d.proxy == *object) {
                    display.connector = Some(name);
                }
            }
            bathynomos_display_v1::Event::Identity { .. } => {}
            bathynomos_display_v1::Event::Removed => {
                state.displays.retain(|display| display.proxy != *object);
                object.destroy();
            }
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut State,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

impl Dispatch<wp_security_context_manager_v1::WpSecurityContextManagerV1, ()> for State {
    fn event(
        _: &mut State,
        _: &wp_security_context_manager_v1::WpSecurityContextManagerV1,
        _: wp_security_context_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

impl Dispatch<wp_security_context_v1::WpSecurityContextV1, ()> for State {
    fn event(
        _: &mut State,
        _: &wp_security_context_v1::WpSecurityContextV1,
        _: wp_security_context_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}
