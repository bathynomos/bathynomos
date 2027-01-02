//! The display that another device shows, through the protocol of the program
//! that sends its pictures.

use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use anyhow::{Context, ensure};
use rustix::fs::{MemfdFlags, memfd_create};
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};

use crate::client::{
    Client, Fill, Role, ScreenLayout, ShellEvent, TouchEvent, Window, WindowSpec, dispatch_until,
    expect_protocol_error,
};
use crate::expected::opaque;
use crate::harness::{Compositor, Frame, TIMEOUT};
use crate::protocols::bathynomos_remote_display::bathynomos_remote_display_manager_v1::{
    self, BathynomosRemoteDisplayManagerV1,
};
use crate::protocols::bathynomos_remote_display::bathynomos_remote_display_v1::{
    self, BathynomosRemoteDisplayV1,
};
use crate::scenario::{
    GAME_A, GAME_B, Game, HOME, capture_centre, connect_game, foreground_game, return_home,
    show_home, show_overlay, start_shell,
};

const OUTPUT: &str = "HDMI-A-1";
const SIZE: (u32, u32) = (640, 480);
const BLACK: [u8; 3] = [0; 3];

/// Long enough for a picture that must not come.
const A_WHILE: Duration = Duration::from_millis(300);

/// The program that sends the pictures to a device.
struct Program {
    connection: Connection,
    queue: EventQueue<Ready>,
    ready: Ready,
    globals: GlobalList,
    shm: wl_shm::WlShm,
    manager: BathynomosRemoteDisplayManagerV1,
}

/// How many pictures came since the last one was asked for.
struct Ready(usize);

impl Program {
    fn connect(compositor: &Compositor) -> anyhow::Result<Program> {
        let socket = compositor.runtime_dir().join("wayland-bathynomos-remote");
        let connection = Connection::from_socket(UnixStream::connect(socket)?)?;
        let (globals, queue) = registry_queue_init(&connection)?;
        let handle = queue.handle();
        Ok(Program {
            shm: globals.bind(&handle, 1..=1, ())?,
            manager: globals.bind(&handle, 1..=1, ())?,
            connection,
            globals,
            queue,
            ready: Ready(0),
        })
    }

    fn create(&self, (width, height): (u32, u32)) -> anyhow::Result<BathynomosRemoteDisplayV1> {
        let handle = self.queue.handle();
        let display = self.manager.create_display(width, height, &handle, ());
        self.connection.flush()?;
        Ok(display)
    }

    fn buffer(
        &self,
        (width, height): (u32, u32),
        format: wl_shm::Format,
    ) -> anyhow::Result<(File, wl_buffer::WlBuffer)> {
        let (width, height) = (width as i32, height as i32);
        let file = File::from(memfd_create("bathynomos-level2", MemfdFlags::CLOEXEC)?);
        file.set_len((4 * width * height) as u64)?;
        let handle = self.queue.handle();
        let pool = self
            .shm
            .create_pool(file.as_fd(), 4 * width * height, &handle, ());
        let buffer = pool.create_buffer(0, width, height, 4 * width, format, &handle, ());
        pool.destroy();
        Ok((file, buffer))
    }

    /// Asks for the next picture, of `size`.
    fn capture(
        &mut self,
        display: &BathynomosRemoteDisplayV1,
        size: (u32, u32),
    ) -> anyhow::Result<Asked> {
        let (memory, buffer) = self.buffer(size, wl_shm::Format::Xrgb8888)?;
        display.capture(&buffer);
        self.connection.flush()?;
        self.ready = Ready(0);
        Ok(Asked { memory, size })
    }

    /// The picture that was asked for, once it is ready.
    fn wait(&mut self, asked: &Asked) -> anyhow::Result<Frame> {
        self.wait_for(asked, TIMEOUT)?
            .with_context(|| format!("no picture within {TIMEOUT:?}"))
    }

    /// The picture that was asked for, if it is ready in `time`.
    fn wait_for(&mut self, asked: &Asked, time: Duration) -> anyhow::Result<Option<Frame>> {
        if !dispatch_until(
            &self.connection,
            &mut self.queue,
            &mut self.ready,
            time,
            |ready| ready.0 > 0,
        )? {
            return Ok(None);
        }
        let (width, height) = asked.size;
        let mut pixels = vec![0; (4 * width * height) as usize];
        asked.memory.read_exact_at(&mut pixels, 0)?;
        Ok(Some(Frame::from_xrgb(width, height, pixels)))
    }

    /// Waits until the compositor has processed everything sent so far.
    fn roundtrip(&mut self) -> anyhow::Result<()> {
        self.queue.roundtrip(&mut self.ready)?;
        Ok(())
    }

    /// Takes pictures until the centre of one is of `colour`.
    fn capture_until(
        &mut self,
        display: &BathynomosRemoteDisplayV1,
        size: (u32, u32),
        colour: [u8; 3],
    ) -> anyhow::Result<Frame> {
        loop {
            let asked = self.capture(display, size)?;
            let frame = self
                .wait(&asked)
                .with_context(|| format!("while waiting for {colour:?}"))?;
            if frame.centre_pixel() == Some(opaque(colour)) {
                return Ok(frame);
            }
        }
    }

    /// Checks that every picture is black for a while.
    fn ensure_black(&mut self, display: &BathynomosRemoteDisplayV1) -> anyhow::Result<()> {
        loop {
            let asked = self.capture(display, SIZE)?;
            match self.wait_for(&asked, A_WHILE)? {
                Some(frame) => frame.check(|_, _| opaque(BLACK))?,
                None => return Ok(()),
            }
        }
    }

    /// Checks that the compositor ends the connection with `code`, an error of `interface`.
    fn ensure_error(mut self, interface: &str, code: u32) -> anyhow::Result<()> {
        let error = expect_protocol_error(&self.connection, &mut self.queue, &mut self.ready)?;
        ensure!(
            error.object_interface == interface && error.code == code,
            "expected error {code} on {interface}, got {error:?}"
        );
        Ok(())
    }
}

/// A picture that was asked for.
struct Asked {
    memory: File,
    size: (u32, u32),
}

impl Dispatch<BathynomosRemoteDisplayV1, ()> for Ready {
    fn event(
        state: &mut Self,
        _display: &BathynomosRemoteDisplayV1,
        event: bathynomos_remote_display_v1::Event,
        _data: &(),
        _connection: &Connection,
        _handle: &QueueHandle<Self>,
    ) {
        match event {
            bathynomos_remote_display_v1::Event::Ready => state.0 += 1,
            bathynomos_remote_display_v1::Event::Failed => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Ready {
    fn event(
        _state: &mut Self,
        _registry: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _connection: &Connection,
        _handle: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Ready: BathynomosRemoteDisplayManagerV1);
delegate_noop!(Ready: wl_shm_pool::WlShmPool);
delegate_noop!(Ready: ignore wl_shm::WlShm);
delegate_noop!(Ready: ignore wl_buffer::WlBuffer);

/// A game of two screens, in front, on a console of one display.
struct Scene {
    compositor: Compositor,
    shell: Client,
    game: Game,
    second: Window,
}

fn start() -> anyhow::Result<(Compositor, Client)> {
    let compositor = Compositor::start(&[&format!("{OUTPUT}:1920x1080")])?;
    compositor.wait_first_frame(OUTPUT)?;
    let mut shell = start_shell(&compositor)?;
    show_home(&mut shell)?;
    Ok((compositor, shell))
}

fn start_game() -> anyhow::Result<Scene> {
    let (compositor, mut shell) = start()?;
    let mut game = connect_game(&mut shell, "ds")?;
    game.client.bind_game()?;
    game.client.show(WindowSpec::opaque(GAME_A).screen(0))?;
    let second = game.client.show(WindowSpec::opaque(GAME_B).screen(1))?;
    foreground_game(&mut shell, "ds")?;
    Ok(Scene {
        compositor,
        shell,
        game,
        second,
    })
}

impl Scene {
    /// Draws the second screen in `colour`, once it has been given the size of the display.
    fn draw_second(&mut self, colour: [u8; 3]) -> anyhow::Result<()> {
        let size = (SIZE.0 as i32, SIZE.1 as i32);
        self.game
            .client
            .wait_toplevel(&self.second, "the size of the remote display", |t| {
                t.size == size
            })?;
        self.game.client.draw(&self.second, Fill::Opaque(colour))
    }
}

#[test]
fn the_second_screen_is_on_the_device_until_it_leaves() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program
        .capture_until(&display, SIZE, GAME_B)?
        .check(|_, _| opaque(GAME_B))?;
    scene
        .compositor
        .capture_until(OUTPUT, |frame| frame.pixel(1900, 540) == opaque(GAME_A))?
        .check(|_, _| opaque(GAME_A))?;

    // As when the program crashes.
    drop((display, program));
    scene
        .compositor
        .capture_until(OUTPUT, |frame| frame.pixel(1900, 540) == opaque(GAME_B))?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    Ok(())
}

#[test]
fn a_picture_is_given_once_it_is_new() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;

    let asked = program.capture(&display, SIZE)?;
    let same = program.wait_for(&asked, A_WHILE)?;
    ensure!(same.is_none(), "the same picture was given again");
    scene.draw_second(GAME_A)?;
    program.wait(&asked)?.check(|_, _| opaque(GAME_A))?;

    // One drawn while none was asked for.
    scene.draw_second(GAME_B)?;
    scene.game.client.request_frame(&scene.second)?;
    scene.game.client.wait_frames(&scene.second, 1)?;
    let asked = program.capture(&display, SIZE)?;
    program.wait(&asked)?.check(|_, _| opaque(GAME_B))
}

#[test]
fn a_picture_has_the_size_that_is_asked_for() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    let right_half = (320, 0, 320, 480);
    scene
        .game
        .client
        .add_subsurface(&scene.second, right_half, GAME_A)?;
    program.capture_until(&display, SIZE, GAME_A)?;
    for (size, colour) in [((320, 240), HOME), ((300, 480), BLACK), ((1280, 960), HOME)] {
        let asked = program.capture(&display, size)?;
        // What makes the picture a new one.
        let corner = (0, 0, 160, 120);
        scene
            .game
            .client
            .add_subsurface(&scene.second, corner, colour)?;
        let frame = program.wait(&asked)?;
        // Pixels next to an edge may be a blend, also with what is around the picture.
        let near = |position: u32, edge: u32| position.abs_diff(edge) <= 3;
        let (corner, middle) = ((size.0 / 4, size.1 / 4), size.0 / 2);
        frame.check(|x, y| {
            let at_edge = [0, corner.0, middle, size.0]
                .iter()
                .any(|&edge| near(x, edge))
                || [0, corner.1, size.1].iter().any(|&edge| near(y, edge));
            if at_edge {
                frame.pixel(x, y)
            } else if x < corner.0 && y < corner.1 {
                opaque(colour)
            } else if x < middle {
                opaque(GAME_B)
            } else {
                opaque(GAME_A)
            }
        })?;
    }
    let size = scene.game.client.toplevel(&scene.second).size;
    ensure!(size == (640, 480), "the game draws its screen at {size:?}");
    Ok(())
}

#[test]
fn a_program_that_asks_for_nothing_does_not_stop_the_game() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let program = Program::connect(&scene.compositor)?;
    let _display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    let drawn = scene.game.client.toplevel(&scene.second).frames;
    for frame in 1..=5 {
        scene.game.client.request_frame(&scene.second)?;
        scene
            .game
            .client
            .wait_frames(&scene.second, drawn + frame)?;
    }
    Ok(())
}

#[test]
fn touches_reach_the_screen_that_the_device_shows() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    scene.game.client.bind_touch()?;
    let surface = scene.second.surface.id();

    display.touch_down(0, 320.0, 120.0);
    display.touch_down(3, 10.0, 20.0);
    display.touch_frame();
    display.touch_motion(0, 400.0, 130.0);
    display.touch_up(3);
    display.touch_frame();
    program.roundtrip()?;
    let down = |id, x, y| TouchEvent::Down {
        surface: surface.clone(),
        id,
        x,
        y,
    };
    let id = |finger: i32| 0x1000_0000 + finger;
    let events = scene.game.client.take_touch_events()?;
    let expected = [
        down(id(0), 320.0, 120.0),
        down(id(3), 10.0, 20.0),
        TouchEvent::Frame,
        TouchEvent::Motion {
            id: id(0),
            x: 400.0,
            y: 130.0,
        },
        TouchEvent::Up { id: id(3) },
        TouchEvent::Frame,
    ];
    ensure!(events == expected, "{events:?}");

    // A menu takes the touches back, here as on every display.
    show_overlay(&mut scene.shell)?;
    display.touch_down(1, 320.0, 120.0);
    display.touch_frame();
    program.roundtrip()?;
    let events = scene.game.client.take_touch_events()?;
    ensure!(events == [TouchEvent::Cancel], "{events:?}");
    Ok(())
}

#[test]
fn a_device_that_leaves_lets_go_of_the_screen() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    scene.game.client.bind_touch()?;
    display.touch_down(0, 320.0, 120.0);
    display.touch_frame();
    display.destroy();
    program.roundtrip()?;
    let events = scene.game.client.take_touch_events()?;
    ensure!(events.last() == Some(&TouchEvent::Cancel), "{events:?}");
    Ok(())
}

#[test]
fn the_device_never_shows_the_interface() -> anyhow::Result<()> {
    let (compositor, mut shell) = start()?;
    // One program for each step, as a capture that waits lasts as long as its display.
    let black = || -> anyhow::Result<()> {
        let mut program = Program::connect(&compositor)?;
        let display = program.create(SIZE)?;
        let asked = program.capture(&display, SIZE)?;
        program.wait(&asked)?.check(|_, _| opaque(BLACK))?;
        program.ensure_black(&display)
    };
    black()?;
    show_overlay(&mut shell)?;
    black()?;
    // The only display goes, and the remote one does not take its place.
    compositor.control_ok(&format!("disconnect {OUTPUT}"))?;
    black()?;
    compositor.control_ok(&format!("connect {OUTPUT}:1920x1080"))?;
    compositor.wait_nth_first_frame(OUTPUT, 2)?;
    shell.roundtrip()?;
    let is_remote =
        |event: &ShellEvent| matches!(event, ShellEvent::PrimaryOutput(name) if name == "Remote-1");
    ensure!(
        !shell.state.shell_events.iter().any(is_remote),
        "the remote display was the primary output"
    );
    Ok(())
}

#[test]
fn a_home_for_the_device_is_not_shown() -> anyhow::Result<()> {
    let (compositor, mut shell) = start()?;
    let mut program = Program::connect(&compositor)?;
    let display = program.create(SIZE)?;
    program.capture_until(&display, SIZE, BLACK)?;
    shell.bind_outputs()?;
    let home = WindowSpec::opaque(GAME_B).role(Role::Home);
    shell.show(home.on_output("Remote-1"))?;
    program.ensure_black(&display)?;
    capture_centre(&compositor, OUTPUT, opaque(HOME), 0)?;
    Ok(())
}

#[test]
fn a_game_in_the_background_leaves_the_device_black() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    return_home(&mut scene.shell, "ds")?;
    program
        .capture_until(&display, SIZE, BLACK)?
        .check(|_, _| opaque(BLACK))
}

#[test]
fn the_second_screen_is_on_the_device_rather_than_on_another_display() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    scene.compositor.control_ok("connect DP-1:1280x720")?;
    scene.compositor.wait_first_frame("DP-1")?;
    capture_centre(&scene.compositor, "DP-1", opaque(GAME_B), 0)?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    scene
        .compositor
        .capture_until("DP-1", |frame| frame.centre_pixel() != Some(opaque(GAME_B)))?;
    capture_centre(&scene.compositor, OUTPUT, opaque(GAME_A), 0)?;
    Ok(())
}

#[test]
fn swapped_screens_are_swapped_on_the_device() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    scene
        .shell
        .set_game_screens("ds", ScreenLayout::Automatic, 0, 1)?;
    program.capture_until(&display, SIZE, GAME_A)?;
    capture_centre(&scene.compositor, OUTPUT, opaque(GAME_B), 0)?;
    Ok(())
}

#[test]
fn memory_that_the_program_takes_back_ends_it_alone() -> anyhow::Result<()> {
    let mut scene = start_game()?;
    let mut program = Program::connect(&scene.compositor)?;
    let display = program.create(SIZE)?;
    scene.draw_second(GAME_B)?;
    program.capture_until(&display, SIZE, GAME_B)?;
    let asked = program.capture(&display, SIZE)?;
    program.roundtrip()?;
    asked.memory.set_len(0)?;
    scene.draw_second(GAME_A)?;
    program.ensure_error("wl_buffer", wl_shm::Error::InvalidFd as u32)?;
    scene
        .compositor
        .wait_log("output disabled output=\"Remote-1\"")?;
    scene.compositor.check_alive()
}

#[test]
fn the_program_sees_its_protocol_and_no_other() -> anyhow::Result<()> {
    let (compositor, shell) = start()?;
    let program = Program::connect(&compositor)?;
    let mut names = program.globals.contents().with_list(|globals| {
        let names = globals.iter().map(|global| global.interface.clone());
        names.collect::<Vec<_>>()
    });
    names.sort();
    ensure!(
        names == [BathynomosRemoteDisplayManagerV1::interface().name, "wl_shm"],
        "{names:?}"
    );
    ensure!(shell.count(BathynomosRemoteDisplayManagerV1::interface().name) == 0);
    Ok(())
}

#[test]
fn misuse_ends_the_connection_of_the_program_alone() -> anyhow::Result<()> {
    use bathynomos_remote_display_manager_v1::Error as ManagerError;
    use bathynomos_remote_display_v1::Error;
    let manager = BathynomosRemoteDisplayManagerV1::interface().name;
    let interface = BathynomosRemoteDisplayV1::interface().name;
    let (compositor, _shell) = start()?;

    let first = Program::connect(&compositor)?;
    let _display = first.create(SIZE)?;
    compositor.wait_log("output enabled output=\"Remote-1\"")?;
    let second = Program::connect(&compositor)?;
    second.create(SIZE)?;
    second.ensure_error(manager, ManagerError::DisplayExists as u32)?;
    // The refused one took nothing from the first.
    let second = Program::connect(&compositor)?;
    second.create(SIZE)?;
    second.ensure_error(manager, ManagerError::DisplayExists as u32)?;
    drop(first);
    compositor.wait_log("output disabled output=\"Remote-1\"")?;

    for size in [(0, 480), (640, 4097)] {
        let program = Program::connect(&compositor)?;
        program.create(size)?;
        program.ensure_error(manager, ManagerError::Size as u32)?;
    }

    let refused = |error: Error, misuse: &dyn Fn(&Program, &BathynomosRemoteDisplayV1)| {
        let program = Program::connect(&compositor)?;
        let display = program.create(SIZE)?;
        misuse(&program, &display);
        program.ensure_error(interface, error as u32)
    };
    refused(Error::Finger, &|_, display| display.touch_up(0))?;
    refused(Error::Finger, &|_, display| {
        display.touch_motion(0, 1.0, 1.0)
    })?;
    refused(Error::Finger, &|_, display| {
        display.touch_down(32, 1.0, 1.0)
    })?;
    refused(Error::Finger, &|_, display| {
        display.touch_down(0, 1.0, 1.0);
        display.touch_down(0, 1.0, 1.0);
    })?;

    let program = Program::connect(&compositor)?;
    let display = program.create(SIZE)?;
    let (_memory, buffer) = program.buffer(SIZE, wl_shm::Format::Argb8888)?;
    display.capture(&buffer);
    program.ensure_error(interface, Error::Buffer as u32)?;

    let mut program = Program::connect(&compositor)?;
    let display = program.create(SIZE)?;
    let asked = program.capture(&display, SIZE)?;
    program.wait(&asked)?;
    let _waits = program.capture(&display, SIZE)?;
    let _too_many = program.capture(&display, SIZE)?;
    program.ensure_error(interface, Error::CapturePending as u32)?;
    compositor.check_alive()
}
