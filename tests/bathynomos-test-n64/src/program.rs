//! The game itself, for the console's main processor and its signal processor.

use bathynomos_test_mips::{
    A0, Assembler, Endian, Label, Reg, S0, S1, S2, S3, S4, S5, S6, T0, T1, T2, T3, ZERO,
};

use crate::cartridge::GAME_ADDRESS;
use crate::joybus::{self, Block};
use crate::picture::{self, BUTTONS, COVERED, List, SQUARE_WORDS, WIDTH};
use crate::{CONTROLLERS_AT, Game, PLAYERS, PRESSED, RELEASED, Rgb, Save, sound};

/// The bytes the game keeps in its save memory.
pub const SIGNATURE: &[u8; 4] = b"HRTH";

/// The background of a first run, and of a run that finds the signature.
pub const FIRST: Rgb = [0xFF, 0x00, 0x00];
pub const AGAIN: Rgb = [0x00, 0xFF, 0x00];

/// The memory of the console that does not go through the processor's caches, as the other chips
/// see it.
const UNCACHED: u32 = 0xA000_0000;
/// What the game keeps there: the picture, the list, the tone, a block for the
/// controllers' bus, and what goes to the battery RAM.
const PICTURE: u32 = 0x0010_0000;
const LIST: u32 = 0x0018_0000;
const TONE: u32 = 0x0019_0000;
const COMMANDS: u32 = 0x001A_0000;
const REPORT: u32 = 0x001A_0100;
const REPORT_BYTES: u32 = CONTROLLERS_AT as u32 + 4 * PLAYERS as u32;

/// The memory of the signal processor, its registers and those of the other chips.
const RSP_DATA: u32 = 0xA400_0000;
const RSP_CODE: u32 = 0xA400_1000;
const RSP_STATUS: u32 = 0xA404_0010;
const RSP_COUNTER: u32 = 0xA408_0000;
const INTERRUPTS: u32 = 0xA430_0000;
const VIDEO: u32 = 0xA440_0000;
const SOUND: u32 = 0xA450_0000;
/// The registers of the parallel interface, which reaches the cartridge.
pub const PI: u32 = 0xA460_0000;
/// The registers of the serial interface, which reaches the lock-out processor.
pub const SERIAL: u32 = 0xA480_0000;

/// Bits of the interrupts.
const STOPPED_INTERRUPT: u32 = 0x01;
const VIDEO_INTERRUPT: u32 = 0x08;
const DRAWN_INTERRUPT: u32 = 0x20;

/// The battery RAM on the bus of the cartridge.
const SRAM: u32 = 0x0800_0000;
/// The first block of the Controller Pak that its list of files leaves free.
const PAK_BLOCK: u16 = 0x0500;

/// Where the signal processor's program finds the ends of the list, the background's colour and the
/// bit it adds to it, and where it leaves the sum: 8 times 16 bits each.
const LIST_ENDS: i16 = 0x00;
const COLOUR: i16 = 0x10;
const ADDED: i16 = 0x20;
const SUM: i16 = 0x30;

/// The game's data in its program.
struct Data {
    list: Label,
    tone: Label,
    signal: Label,
    read_controllers: Label,
    wake: [Label; PLAYERS],
    /// By player: to stop the motor, and to run it.
    motor: [[Label; 2]; PLAYERS],
}

pub fn program(game: Game) -> anyhow::Result<Vec<u8>> {
    let list = List::new(game, PICTURE);
    let list_bytes: Vec<u8> = list
        .words
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .collect();
    let tone = sound::tone();
    let signal = signal_program()?;

    let mut a = Assembler::new(Endian::Big, GAME_ADDRESS);
    let main = a.label();
    a.j(main);
    let data = Data {
        list: a.data(&list_bytes),
        tone: a.data(&tone),
        signal: a.data(&signal),
        read_controllers: a.data(&joybus::read_controllers()),
        wake: std::array::from_fn(|player| a.data(&joybus::wake_motor(player))),
        motor: std::array::from_fn(|player| {
            [false, true].map(|runs| a.data(&joybus::run_motor(player, runs)))
        }),
    };
    let exchange = exchange(&mut a);

    a.bind(main);
    choose_background(&mut a, game.save, exchange);
    copy(&mut a, data.list, UNCACHED + LIST, list_bytes.len());
    copy(&mut a, data.tone, UNCACHED + TONE, tone.len());
    copy(&mut a, data.signal, RSP_CODE, signal.len());
    prepare_signal(&mut a, list_bytes.len() as u32);
    for wake in data.wake {
        a.la(A0, wake);
        a.jal(exchange);
    }
    start_sound(&mut a, game);
    for (register, value) in (0..).zip(picture::video(game, PICTURE)) {
        store(&mut a, VIDEO + 4 * register, value);
    }

    a.move_(S6, ZERO);
    let every_picture = a.here();
    wait_until_set(&mut a, INTERRUPTS + 0x08, VIDEO_INTERRUPT);
    store(&mut a, VIDEO + 0x10, 0);
    if game.interlaced {
        show_field(&mut a);
    }
    a.la(A0, data.read_controllers);
    a.jal(exchange);
    read_answers(&mut a);
    if game.save == Save::Sram {
        write_sram(&mut a);
    }
    show_controllers(&mut a, &list);
    show_pulse(&mut a, &list);
    run_motors(&mut a, &data.motor, exchange);
    draw(&mut a, &list);
    queue_sound(&mut a, tone.len() as u32);
    a.j(every_picture);
    a.assemble()
}

/// Adds the bit of a covered pixel to the background's colour, then has the list drawn.
fn signal_program() -> anyhow::Result<Vec<u8>> {
    /// Loads or stores a whole vector register.
    fn vector(a: &mut Assembler, opcode: u32, register: u32, address: i16) {
        a.word(opcode << 26 | register << 16 | 0x04 << 11 | address as u32 >> 4);
    }
    const LOAD: u32 = 0x32;
    const STORE: u32 = 0x3A;
    let mut a = Assembler::new(Endian::Big, 0);
    vector(&mut a, LOAD, 1, COLOUR);
    vector(&mut a, LOAD, 2, ADDED);
    a.word(0x4A00_0000 | 2 << 16 | 1 << 11 | 3 << 6 | 0x2A); // $v3 = $v1 | $v2
    vector(&mut a, STORE, 3, SUM);
    a.lw(T0, LIST_ENDS, ZERO);
    a.lw(T1, LIST_ENDS + 4, ZERO);
    a.word(0x4088_4000); // the list starts at $t0,
    a.word(0x4089_4800); // and ends at $t1
    a.word(0x0000_000D); // stop
    a.assemble()
}

fn store(a: &mut Assembler, address: u32, value: u32) {
    a.li(T1, value);
    store_register(a, address, T1);
}

fn store_register(a: &mut Assembler, address: u32, value: Reg) {
    a.li(T0, address);
    a.sw(value, 0, T0);
}

fn wait_until(a: &mut Assembler, address: u32, bits: u32, wait: fn(&mut Assembler, Label)) {
    a.li(T0, address);
    a.li(T2, bits);
    let again = a.here();
    a.lw(T1, 0, T0);
    a.and(T1, T1, T2);
    wait(a, again);
}

/// Waits until none of `bits` is set at `address`.
pub fn wait_until_clear(a: &mut Assembler, address: u32, bits: u32) {
    wait_until(a, address, bits, |a, again| a.bne(T1, ZERO, again));
}

/// Waits until one of `bits` is set at `address`.
fn wait_until_set(a: &mut Assembler, address: u32, bits: u32) {
    wait_until(a, address, bits, |a, again| a.beq(T1, ZERO, again));
}

/// Copies `bytes` bytes, a whole number of words, from the program to `to`.
fn copy(a: &mut Assembler, from: Label, to: u32, bytes: usize) {
    a.la(T0, from);
    a.li(T1, to);
    a.li(T2, bytes as u32);
    let next = a.here();
    a.lw(T3, 0, T0);
    a.sw(T3, 0, T1);
    a.addiu(T0, T0, 4);
    a.addiu(T1, T1, 4);
    a.addiu(T2, T2, -4);
    a.bne(T2, ZERO, next);
}

/// A routine that sends the block at `A0` on the controllers' bus, and leaves the answers in
/// [`COMMANDS`].
fn exchange(a: &mut Assembler) -> Label {
    /// The lock-out processor's memory, and the registers that copy it from there and to there.
    const PIF: u32 = 0x1FC0_07C0;
    const FROM_PIF: u32 = SERIAL + 0x04;
    const TO_PIF: u32 = SERIAL + 0x10;
    let entry = a.here();
    a.li(T0, UNCACHED + COMMANDS);
    for offset in (0..joybus::BLOCK as i16).step_by(4) {
        a.lw(T1, offset, A0);
        a.sw(T1, offset, T0);
    }
    for direction in [TO_PIF, FROM_PIF] {
        store(a, SERIAL, COMMANDS);
        store(a, direction, PIF);
        wait_until_clear(a, SERIAL + 0x18, 0x3);
    }
    a.ret();
    entry
}

/// Moves the report between the console's memory and the battery RAM.
fn move_report(a: &mut Assembler, register: u32) {
    store(a, PI, REPORT);
    store(a, PI + 0x04, SRAM);
    store(a, PI + register, REPORT_BYTES - 1);
    wait_until_clear(a, PI + 0x10, 0x3);
}

fn write_sram(a: &mut Assembler) {
    move_report(a, 0x08);
}

/// Leaves the background in `S1`: [`AGAIN`] when the save memory holds the signature, else
/// [`FIRST`] once it is written.
fn choose_background(a: &mut Assembler, save: Save, exchange: Label) {
    let send = |a: &mut Assembler, block: Block| {
        let (over, sent) = (a.label(), a.label());
        a.j(over);
        a.bind(sent);
        a.data(&block);
        a.bind(over);
        a.la(A0, sent);
        a.jal(exchange);
    };
    let found = a.label();
    let signature = u32::from_be_bytes(*SIGNATURE);
    let read = match save {
        Save::Sram => {
            // The timing of the battery RAM on the bus.
            for (register, value) in [(0x24, 0x05), (0x28, 0x0C), (0x2C, 0x0D), (0x30, 0x02)] {
                store(a, PI + register, value);
            }
            move_report(a, 0x0C);
            REPORT
        }
        Save::Eeprom => {
            send(a, joybus::read_eeprom());
            COMMANDS + joybus::READ_AT as u32
        }
        Save::ControllerPak => {
            send(a, joybus::read_pak(PAK_BLOCK));
            COMMANDS + joybus::READ_AT as u32
        }
    };
    a.li(T0, UNCACHED + read);
    a.lw(T0, 0, T0);
    a.li(T1, signature);
    a.li(S1, picture::pixel(AGAIN) & !COVERED);
    a.beq(T0, T1, found);
    a.li(S1, picture::pixel(FIRST) & !COVERED);
    match save {
        Save::Sram => {
            store(a, UNCACHED + REPORT, signature);
            write_sram(a);
        }
        Save::Eeprom => {
            let mut data = [0; 8];
            data[..SIGNATURE.len()].copy_from_slice(SIGNATURE);
            send(a, joybus::write_eeprom(&data));
        }
        Save::ControllerPak => {
            let mut data = [0; 32];
            data[..SIGNATURE.len()].copy_from_slice(SIGNATURE);
            send(a, joybus::write_pak(0, PAK_BLOCK, &data));
        }
    }
    a.bind(found);
}

/// Gives the signal processor what it works on.
fn prepare_signal(a: &mut Assembler, list_bytes: u32) {
    let at = |offset: i16| RSP_DATA + offset as u32;
    store(a, at(LIST_ENDS), LIST);
    store(a, at(LIST_ENDS + 4), LIST + list_bytes);
    a.sll(S2, S1, 16);
    a.or(S2, S2, S1);
    for word in (0..16).step_by(4) {
        store_register(a, at(COLOUR + word), S2);
        store(a, at(ADDED + word), COVERED * 0x0001_0001);
    }
}

fn start_sound(a: &mut Assembler, game: Game) {
    for (register, value) in [
        (0x00, TONE),
        (0x08, 1), // on
        (0x10, sound::sample_ticks(game.television) - 1),
        (0x14, 15), // 16 bits
    ] {
        store(a, SOUND + register, value);
    }
}

/// Fills the queue of the sound with the tone.
fn queue_sound(a: &mut Assembler, bytes: u32) {
    let full = a.label();
    let next = a.here();
    a.li(T0, SOUND);
    a.lw(T1, 0x0C, T0);
    a.bltz(T1, full);
    a.li(T1, bytes);
    a.sw(T1, 0x04, T0);
    a.j(next);
    a.bind(full);
}

/// Shows the lines of the field that the television draws next.
fn show_field(a: &mut Assembler) {
    let even = a.label();
    a.li(T0, VIDEO);
    a.lw(T1, 0x10, T0);
    a.andi(T1, T1, 1);
    a.li(T2, PICTURE);
    a.beq(T1, ZERO, even);
    a.li(T2, PICTURE + WIDTH * 2);
    a.bind(even);
    a.sw(T2, 0x04, T0);
}

/// Copies what the controllers answered to the report.
fn read_answers(a: &mut Assembler) {
    a.li(T0, UNCACHED + COMMANDS);
    a.li(T1, UNCACHED + REPORT);
    for player in 0..PLAYERS {
        let connected = a.label();
        a.lw(T2, (joybus::ANSWERS_AT + 8 * player) as i16, T0);
        a.lbu(T3, (joybus::EXPECTED_AT + 8 * player) as i16, T0);
        a.andi(T3, T3, 0x80);
        a.beq(T3, ZERO, connected);
        a.addiu(T2, ZERO, -1);
        a.bind(connected);
        a.sw(T2, (CONTROLLERS_AT + 4 * player) as i16, T1);
    }
}

/// Sets the colours of the squares. No button of a controller that is not connected is pressed.
fn show_controllers(a: &mut Assembler, list: &List) {
    a.li(S0, UNCACHED + REPORT + CONTROLLERS_AT as u32);
    a.li(S2, UNCACHED + LIST + 4 * list.squares as u32);
    a.li(S3, PLAYERS as u32);
    let next_player = a.here();
    let connected = a.label();
    a.lw(S4, 0, S0);
    a.addiu(T0, ZERO, -1);
    a.bne(S4, T0, connected);
    a.move_(S4, ZERO);
    a.bind(connected);
    a.li(S5, BUTTONS);

    let next_button = a.here();
    let pressed = a.label();
    a.li(T1, picture::pixels(PRESSED));
    a.bltz(S4, pressed);
    a.li(T1, picture::pixels(RELEASED));
    a.bind(pressed);
    a.sw(T1, 0, S2);
    a.sll(S4, S4, 1);
    a.addiu(S2, S2, 4 * SQUARE_WORDS as i16);
    a.addiu(S5, S5, -1);
    a.bne(S5, ZERO, next_button);

    a.addiu(S0, S0, 4);
    a.addiu(S3, S3, -1);
    a.bne(S3, ZERO, next_player);
}

/// Makes the changing rectangle bluer than in the last picture.
fn show_pulse(a: &mut Assembler, list: &List) {
    const DARKEST: i16 = picture::pixel(RELEASED) as i16;
    const BLUE: u16 = (picture::pixel([0x00, 0x00, 0xFF]) & !COVERED) as u16;
    a.addiu(S6, S6, 2);
    a.andi(T1, S6, BLUE);
    a.addiu(T1, T1, DARKEST);
    a.sll(T2, T1, 16);
    a.or(T1, T1, T2);
    store_register(a, UNCACHED + LIST + 4 * list.pulse as u32, T1);
}

/// Runs the motor in each controller whose Z button is held.
fn run_motors(a: &mut Assembler, motor: &[[Label; 2]; PLAYERS], exchange: Label) {
    const Z: u32 = 0x2000_0000;
    for (player, &[stop, run]) in motor.iter().enumerate() {
        let (held, send) = (a.label(), a.label());
        a.li(T0, UNCACHED + REPORT + (CONTROLLERS_AT + 4 * player) as u32);
        a.lw(T0, 0, T0);
        a.li(T1, Z);
        a.and(T0, T0, T1);
        a.bne(T0, ZERO, held);
        a.la(A0, stop);
        a.j(send);
        a.bind(held);
        a.la(A0, run);
        a.bind(send);
        a.jal(exchange);
    }
}

/// Draws the picture, with the background that the signal processor worked out for the last one.
fn draw(a: &mut Assembler, list: &List) {
    const FORGET_DRAWN: u32 = 0x0800;
    /// Starts the signal processor, which forgets that it stopped and tells when it does again.
    const START: u32 = 0x010D;
    a.li(T0, RSP_DATA);
    a.lw(T1, SUM, T0);
    store_register(a, UNCACHED + LIST + 4 * list.background as u32, T1);
    store(a, INTERRUPTS, FORGET_DRAWN);
    store(a, RSP_COUNTER, 0);
    store(a, RSP_STATUS, START);
    wait_until_set(a, INTERRUPTS + 0x08, STOPPED_INTERRUPT);
    wait_until_set(a, INTERRUPTS + 0x08, DRAWN_INTERRUPT);
}
