//! The tests of the core of the Nintendo 64, with the game that `bathynomos-test-n64` makes.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};
use bathynomos_games::GameButton;
use bathynomos_test_n64::{
    AGAIN, BAR_WIDTH, BARS, BARS_AT, BARS_HEIGHT, CONTROLLERS_AT, FIRST, Game, PLAYERS, PULSE_AT,
    PULSE_SIZE, Rgb, SIGNATURE, Save, Television,
};
use rustix::process::Signal;

use crate::controls::{self, Control};
use crate::games::BLACK;
use crate::libretro::Memory;
use crate::machine::Machine;
use crate::support::harness::{self, Frame, Game as Running, GameHost as _, Launch, Session};
use crate::support::kept::{Run, read_kept_save};
use crate::video::layout;
use crate::{SERIAL, core_library, game_loaded_field, manifest_arguments};

pub const CORE: &str = "mupen64plus-next";
const FILE_NAME: &str = "game.z64";

/// The picture of an American console once its edges are cut: the core gives two pixels for one of
/// the game in a row.
const PICTURE: (u32, u32) = (598, 224);
/// What is cut from a side, in pixels of the core, and from the top, in lines.
const CUT: (u32, u32) = (21, 8);

/// The power of a GPU, as the shell gives it to the game host, that draws four times the console's
/// pixels in both directions, which covers the output's.
const GPU_POWER: &str = "1638";

/// The game for an American console that keeps its save in `save`.
const fn american(save: Save) -> Game {
    Game {
        television: Television::Ntsc,
        save,
        interlaced: false,
    }
}
const GAME: Game = american(Save::Sram);

/// The core's save memory: the save chip, the Controller Paks, the battery RAM, then the flash
/// memory. The battery RAM is in words of the machine that runs the core.
const SAVE_MEMORY: usize = 0x4_8800;
const PAK_BLOCK_AT: usize = 0x800 + 0x500;
const SRAM_AT: usize = 0x2_0800;

/// Where the save memory holds the signature of each kind of game.
const SIGNATURES: [(Save, usize); 3] = [
    (Save::Eeprom, 0),
    (Save::ControllerPak, PAK_BLOCK_AT),
    (Save::Sram, SRAM_AT),
];

/// What a controller tells the game: its buttons, and its stick to the right and up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Told {
    pub buttons: u16,
    stick: [i8; 2],
}

const AT_REST: Told = Told {
    buttons: 0,
    stick: [0; 2],
};

const fn pressed(buttons: u16) -> Told {
    Told { buttons, ..AT_REST }
}

const fn pushed(right: i8, up: i8) -> Told {
    Told {
        buttons: 0,
        stick: [right, up],
    }
}

const A: u16 = 0x8000;
const B: u16 = 0x4000;
const Z: u16 = 0x2000;
const START: u16 = 0x1000;
const L: u16 = 0x0020;
const R: u16 = 0x0010;
const C_UP: u16 = 0x0008;
const C_DOWN: u16 = 0x0004;
const C_LEFT: u16 = 0x0002;
const C_RIGHT: u16 = 0x0001;

/// How far the core lets the stick go, as the one of the console does.
const TRAVEL: i8 = 80;

/// Every control of the player's controller, and what the game is told of it.
pub const CONTROLS: [(Control, Told); 24] = [
    (controls::SOUTH, pressed(A)),
    (controls::WEST, pressed(B)),
    (controls::L2, pressed(Z)),
    (controls::START, pressed(START)),
    (controls::UP, pressed(0x0800)),
    (controls::DOWN, pressed(0x0400)),
    (controls::LEFT, pressed(0x0200)),
    (controls::RIGHT, pressed(0x0100)),
    (controls::L1, pressed(L)),
    (controls::R1, pressed(R)),
    (controls::RIGHT_STICK_UP, pressed(C_UP)),
    (controls::RIGHT_STICK_DOWN, pressed(C_DOWN)),
    (controls::RIGHT_STICK_LEFT, pressed(C_LEFT)),
    (controls::RIGHT_STICK_RIGHT, pressed(C_RIGHT)),
    (controls::STICK_UP, pushed(0, TRAVEL)),
    (controls::STICK_DOWN, pushed(0, -TRAVEL)),
    (controls::STICK_LEFT, pushed(-TRAVEL, 0)),
    (controls::STICK_RIGHT, pushed(TRAVEL, 0)),
    (controls::EAST, AT_REST),
    (controls::NORTH, AT_REST),
    (controls::SELECT, AT_REST),
    (controls::R2, AT_REST),
    (controls::L3, AT_REST),
    (controls::R3, AT_REST),
];

/// While the right trigger is held, the four buttons under the right thumb are the C buttons.
const WITH_R2: [(Control, u16); 4] = [
    (controls::NORTH, C_UP),
    (controls::SOUTH, C_DOWN),
    (controls::WEST, C_LEFT),
    (controls::EAST, C_RIGHT),
];

/// The marks on the console's controller, and the buttons they press.
pub const MARKS: [(GameButton, u32); 6] = [
    (GameButton::A, A as u32),
    (GameButton::B, B as u32),
    (GameButton::Z, Z as u32),
    (GameButton::L, L as u32),
    (GameButton::R, R as u32),
    (GameButton::Start, START as u32),
];

fn save_memory(machine: &Machine) -> anyhow::Result<&[u8]> {
    machine
        .core
        .memory(Memory::SaveRam)
        .context("the core exposes no save memory")
}

/// What the game was told by the controller of each player, if there is one.
fn told(machine: &Machine) -> anyhow::Result<[Option<Told>; PLAYERS]> {
    let report = &save_memory(machine)?[SRAM_AT + CONTROLLERS_AT..];
    let mut words = report.as_chunks().0.iter();
    let mut next = || Some(u32::from_ne_bytes(*words.next()?)).filter(|&word| word != u32::MAX);
    Ok(std::array::from_fn(|_| {
        next().map(|word| {
            let [high, low, right, up] = word.to_be_bytes();
            Told {
                buttons: u16::from_be_bytes([high, low]),
                stick: [right.cast_signed(), up.cast_signed()],
            }
        })
    }))
}

fn run_until_told(machine: &mut Machine, expected: [Told; PLAYERS]) -> anyhow::Result<()> {
    const LIMIT: usize = 60;
    for _ in 0..LIMIT {
        machine.run(1)?;
        if told(machine)? == expected.map(Some) {
            return Ok(());
        }
    }
    bail!(
        "not {expected:x?} within {LIMIT} frames, but {:x?}",
        told(machine)?
    )
}

/// Starts `game` with four controllers.
fn start(game: Game) -> anyhow::Result<Machine> {
    let pads = (0..PLAYERS)
        .map(|_| controls::controller(CORE))
        .collect::<Result<_, _>>()?;
    let mut machine = Machine::load(CORE, FILE_NAME, game.rom()?, pads)?;
    machine.run(30)?;
    Ok(machine)
}

#[test]
fn n64_controls() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut machine = start(GAME)?;
    for player in 0..PLAYERS {
        for (control, told) in CONTROLS {
            for (is_pressed, told) in [(true, told), (false, AT_REST)] {
                machine.player.pads[player].apply(control.event(is_pressed));
                let mut expected = [AT_REST; PLAYERS];
                expected[player] = told;
                // Long enough for a button that should not be pressed to be.
                machine.run(4)?;
                run_until_told(&mut machine, expected)
                    .with_context(|| format!("player {player}, {control:?}, {is_pressed}"))?;
            }
        }
    }
    machine.player.pads[0].apply(controls::R2.event(true));
    for (control, button) in WITH_R2 {
        machine.player.pads[0].apply(control.event(true));
        run_until_told(&mut machine, [pressed(button), AT_REST, AT_REST, AT_REST])
            .with_context(|| format!("{control:?} with the right trigger"))?;
        machine.player.pads[0].apply(control.event(false));
    }
    Ok(())
}

#[test]
fn n64_speed_and_sound() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    controls::check_machine_speed_and_sound(&mut start(GAME)?, 60.0)
}

/// A game sold in Europe runs at the speed of its televisions.
#[test]
fn a_european_n64_game_runs_at_its_speed() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let game = Game {
        television: Television::Pal,
        ..GAME
    };
    controls::check_machine_speed_and_sound(&mut start(game)?, 50.0)
}

/// Each game finds what the host restored, wherever its cartridge keeps it.
#[test]
fn n64_games_find_their_saves_again() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (save, at) in SIGNATURES {
        let machine = start(american(save))?;
        let saved = save_memory(&machine)?.to_vec();
        ensure!(saved.len() == SAVE_MEMORY, "{} bytes", saved.len());
        let signature = match save {
            Save::Sram => u32::from_be_bytes(*SIGNATURE).to_ne_bytes(),
            Save::Eeprom | Save::ControllerPak => *SIGNATURE,
        };
        ensure!(saved[at..].starts_with(&signature), "{save:?}");
        ensure!(background(&machine)? == seen(FIRST), "{save:?}");
        drop(machine);

        let mut machine = Machine::load(CORE, FILE_NAME, american(save).rom()?, Vec::new())?;
        machine
            .core
            .memory_mut(Memory::SaveRam)
            .context("the core exposes no save memory")?
            .copy_from_slice(&saved);
        machine.run(30)?;
        ensure!(background(&machine)? == seen(AGAIN), "{save:?}");
    }
    Ok(())
}

/// The controllers have a Rumble Pak, but for the first one when the game can save on a Controller
/// Pak alone.
#[test]
fn an_n64_game_makes_the_controller_vibrate() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (save, vibrates) in [(Save::Sram, true), (Save::ControllerPak, false)] {
        let mut machine = start(american(save))?;
        ensure!(!machine.player.vibrates);
        machine.player.pads[0].apply(controls::L2.event(true));
        machine.run(10)?;
        ensure!(machine.player.vibrates == vibrates, "{save:?}");
    }
    Ok(())
}

#[test]
fn mupen64plus_draws_at_the_scale_of_each_level() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    Machine::check_levels(CORE, FILE_NAME, &GAME.rom()?, PICTURE)
}

#[test]
fn mupen64plus_goes_down_a_level_in_play() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    Machine::check_levels_go_down(CORE, FILE_NAME, &GAME.rom()?, PICTURE)
}

/// The two fields of an interlaced picture make one of twice the lines.
#[test]
fn an_interlaced_n64_picture_has_the_lines_of_both_fields() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let machine = start(Game {
        interlaced: true,
        ..GAME
    })?;
    let (width, pixels) = machine.drawn()?.context("the core drew nothing")?;
    let height = pixels.len() as u32 / width;
    ensure!(
        (width, height) == (PICTURE.0, 2 * PICTURE.1),
        "{width}x{height}"
    );
    let row = |y: u32| &pixels[(y * width) as usize..][..width as usize];
    let top = 2 * (BARS_AT.1 - CUT.1);
    // Each row between two lines of a field mixes them, so an edge is two rows wide.
    for y in top + 1..top + 2 * BARS_HEIGHT - 1 {
        let x = 2 * (BARS_AT.0 + BAR_WIDTH / 2) - CUT.0;
        ensure!(row(y)[x as usize] == seen(BARS[0]), "row {y}");
    }
    ensure!(row(top - 2).iter().all(|&pixel| pixel == seen(FIRST)));
    Ok(())
}

/// The console has 5 bits for each part of a colour.
fn seen(colour: Rgb) -> Rgb {
    colour.map(|part| part & 0xF8)
}

/// The colour of the game's background in the picture drawn last.
fn background(machine: &Machine) -> anyhow::Result<Rgb> {
    let (_, pixels) = machine.drawn()?.context("the core drew nothing")?;
    pixels.first().copied().context("an empty picture")
}

/// Where an output shows the picture.
fn picture() -> layout::Rect {
    let (width, height) = harness::OUTPUT_SIZE;
    layout::fit(width, height, 4.0 / 3.0)
}

/// The colour that an output shows at a place of the game's picture.
fn at(frame: &Frame, (x, y): (u32, u32)) -> Rgb {
    let rect = picture();
    frame.pixel(
        rect.x + (2 * x - CUT.0) * rect.width / PICTURE.0,
        rect.y + (y - CUT.1) * rect.height / PICTURE.1,
    )
}

/// Whether an output shows the picture of the game to its edges, and black around it.
fn shows(frame: &Frame, background: Rgb) -> bool {
    let rect = picture();
    let corners = [rect.x, rect.right() - 1]
        .into_iter()
        .flat_map(|x| [rect.y, rect.bottom() - 1].map(|y| frame.pixel(x, y)));
    let middle = BARS_AT.1 + BARS_HEIGHT / 2;
    let mut bars = (0..)
        .zip(BARS)
        .map(|(bar, colour)| (BARS_AT.0 + BAR_WIDTH * bar + BAR_WIDTH / 2, colour));
    corners.into_iter().all(|colour| colour == seen(background))
        && bars.all(|(x, colour)| at(frame, (x, middle)) == seen(colour))
        && frame.pixel(rect.x - 1, rect.y) == BLACK
}

/// Starts the game host as the shell does.
fn host(session: &Session, gpu_power: &str, cache: &Path) -> anyhow::Result<Running> {
    let mut arguments = manifest_arguments(CORE)?;
    arguments.extend(["--gpu-power", gpu_power].map(str::to_owned));
    session.start_game(&Launch {
        core: &core_library(CORE)?,
        system: "n64",
        file_name: FILE_NAME,
        content: &GAME.rom()?,
        options: &arguments.iter().map(String::as_str).collect::<Vec<_>>(),
        cache: Some(cache),
    })
}

#[test]
fn mupen64plus_runs_an_n64_game_and_finds_its_save_again() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = Session::start()?;
    for (background, gpu_power, scale) in [(FIRST, "unknown", 1), (AGAIN, GPU_POWER, 4)] {
        let cache = tempfile::tempdir()?;
        let mut game = host(&session, gpu_power, cache.path())?;
        game.connect()?;
        let size = (
            game_loaded_field(&game, "width")? as u32,
            game_loaded_field(&game, "height")? as u32,
        );
        ensure!(size == (PICTURE.0 * scale, PICTURE.1 * scale), "{size:?}");
        session
            .capture_until(|frame| shows(frame, background))
            .with_context(|| format!("log:\n{}", game.log()))?;
        game.signal(Signal::TERM)?;
        ensure!(game.exit_code()? == 0, "log:\n{}", game.log());
        ensure!(
            !game.log().contains("core message"),
            "the core has something to say:\n{}",
            game.log()
        );
        let warnings = crate::environment_warnings(&game);
        ensure!(warnings.is_empty(), "{}", warnings.join("\n"));
    }
    Ok(())
}

#[test]
fn a_kept_n64_save_is_read() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let cache = tempfile::tempdir()?;
    let signature = u32::from_be_bytes(*SIGNATURE).to_ne_bytes();
    read_kept_save(
        "n64",
        |session, run| {
            let game = host(session, "unknown", cache.path())?;
            game.connect()?;
            let background = match run {
                Run::First => FIRST,
                Run::Kept => AGAIN,
            };
            session
                .capture_until(|frame| shows(frame, background))
                .with_context(|| format!("log:\n{}", game.log()))?;
            Ok(game)
        },
        |session| {
            session.save_dir().is_ok_and(|saves| {
                bathynomos_test_save::saved_ram(&saves)
                    .is_some_and(|ram| ram[SRAM_AT..].starts_with(&signature))
            })
        },
    )
}

#[test]
fn an_n64_game_pauses_and_resumes() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = Session::start()?;
    let cache = tempfile::tempdir()?;
    let game = host(&session, GPU_POWER, cache.path())?;
    let client = game.connect()?;
    session.capture_until(|frame| shows(frame, FIRST))?;
    let pulse = |frame: &Frame| {
        at(
            frame,
            (PULSE_AT.0 + PULSE_SIZE.0 / 2, PULSE_AT.1 + PULSE_SIZE.1 / 2),
        )
    };
    let runs = || -> anyhow::Result<()> {
        let before = pulse(&session.capture()?);
        session.capture_until(|frame| pulse(frame) != before)?;
        Ok(())
    };
    runs()?;
    client.pause()?;
    // The last frame may still be on its way to the screen.
    std::thread::sleep(Duration::from_millis(200));
    let paused = pulse(&session.capture()?);
    std::thread::sleep(Duration::from_millis(200));
    ensure!(pulse(&session.capture()?) == paused, "it runs while paused");
    client.resume()?;
    runs()
}

#[test]
fn an_n64_game_closes_before_its_first_frame() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    drop(Machine::load(CORE, FILE_NAME, GAME.rom()?, Vec::new())?);
    Ok(())
}

/// A file that is not a cartridge is refused.
#[test]
fn a_file_without_an_n64_header_is_refused() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    ensure!(Machine::load(CORE, FILE_NAME, vec![0xA5; 0x1000], Vec::new()).is_err());
    Ok(())
}
