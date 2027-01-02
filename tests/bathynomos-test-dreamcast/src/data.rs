//! What the program reads: the values of the console's registers, the shapes it draws, its
//! sound, and what it asks of the devices on the bus of the controllers.

use crate::code::GAME;
use crate::{CARD_SCREEN, Game, Region, SIGNATURE, is_dark_on_card};

/// Where the program finds its data, from its own start, and each part of them there, as its
/// code has it.
const DATA: usize = 0x2000;
const STEP: usize = 0;
const REGISTERS: usize = 4;
const SOUND: usize = 0x200;
const PLAIN: usize = 0x260;
const HEADER: usize = 0x2A0;
const COURSE: usize = 0x2B0;
const CONTROLLERS: usize = 0x300;
const LOAD: usize = 0x400;
const STORE: usize = 0x500;
/// The size of each request that writes the save, whose room is a word more than it takes.
const STORED: usize = 4 * 38;
/// What it asks as it starts.
const START: usize = 0x800;
const SIZE: usize = 0xA00;

/// Where the devices answer.
const ANSWERS: u32 = 0x0C03_0000;
const VIBRATION_ANSWER: u32 = ANSWERS + 0x200;
const SAVE_ANSWER: u32 = ANSWERS + 0x400;
const SCREEN_ANSWER: u32 = ANSWERS + 0x600;

/// Where the program has the header of the disc read to.
const SECTOR: u32 = 0xAC04_0000;

/// The block of the memory unit that holds the save.
pub const BLOCK: u32 = 100;

/// What a device is, as it tells: a controller, a memory unit, a vibration pack.
const CONTROLLER: u32 = 0x0100_0000;
const STORAGE: u32 = 0x0200_0000;
const VIBRATION: u32 = 0x0000_0100;
/// The screen of a memory unit.
const SCREEN: u32 = 0x0400_0000;

/// Where a device is on its port: the controller, or what is in one of its two slots.
const MAIN: u32 = 0x20;
const FIRST_SLOT: u32 = 1;
const SECOND_SLOT: u32 = 2;

/// Commands of the bus.
const GET_CONDITION: u32 = 9;
const READ: u32 = 11;
const WRITE: u32 = 12;
const END_OF_WRITE: u32 = 13;
const SET_CONDITION: u32 = 14;

/// The program and its data as they are in memory.
pub fn with_program(game: Game) -> Vec<u8> {
    let mut image: Vec<u8> = GAME.iter().flat_map(|word| word.to_le_bytes()).collect();
    assert!(image.len() <= DATA);
    image.resize(DATA + SIZE, 0);
    let mut put = |at: usize, words: &[u32]| {
        for (place, word) in image[DATA + at..].as_chunks_mut().0.iter_mut().zip(words) {
            assert_eq!(*place, [0; 4], "{at:#x}");
            *place = word.to_le_bytes();
        }
    };
    put(STEP, &[game.step]);
    let registers: Vec<u32> = registers(game.region)
        .into_iter()
        .flat_map(|(at, value)| [at, value])
        .collect();
    put(REGISTERS, &registers);
    put(SOUND, &SOUND_CHANNEL);
    // Shapes of one colour, without a texture, that hide nothing.
    put(PLAIN, &[0x8000_0000, 0xE000_0000, 0x2080_0000]);
    put(HEADER, &[crate::disc::START + 150, 1, SECTOR, 0]);
    put(COURSE, &[game.course as u32]);

    let controllers: Vec<_> = (0..4)
        .map(|port| Request {
            port,
            unit: MAIN,
            command: GET_CONDITION,
            answer: ANSWERS + 0x40 * port,
            words: vec![CONTROLLER],
        })
        .collect();
    put(CONTROLLERS, &list(&controllers));
    let vibration = |command, words: [u32; 2]| Request {
        port: 0,
        unit: SECOND_SLOT,
        command,
        answer: VIBRATION_ANSWER,
        words: [&[VIBRATION], &words[..]].concat(),
    };
    let screen = Request {
        port: 0,
        unit: FIRST_SLOT,
        command: WRITE,
        answer: SCREEN_ANSWER,
        words: [&[SCREEN, 0], &card_screen()[..]].concat(),
    };
    put(
        START,
        &list(&[
            vibration(WRITE, [0, 0x00FF_0002]), // stops by itself after a minute
            vibration(SET_CONDITION, [0x0010_7011, 0]),
            screen,
        ]),
    );
    let save = |command, phase: u32, data: &[u32]| Request {
        port: 0,
        unit: FIRST_SLOT,
        command,
        answer: SAVE_ANSWER,
        words: [&[STORAGE, BLOCK << 24 | phase << 8], data].concat(),
    };
    put(LOAD, &list(&[save(READ, 0, &[])]));
    let mut at = STORE;
    for phase in 0..=4 {
        let mut block = [0; 32];
        if phase == 0 {
            block[0] = u32::from_le_bytes(SIGNATURE);
        }
        let request = if phase < 4 {
            save(WRITE, phase, &block)
        } else {
            save(END_OF_WRITE, phase, &[])
        };
        put(at, &list(&[request]));
        at += STORED;
    }
    image
}

/// What the program shows on the memory unit: a bit for each point, from the last one to the first.
fn card_screen() -> [u32; 48] {
    let (width, height) = CARD_SCREEN;
    let mut bytes = [0; 192];
    for point in 0..width * height {
        let (x, y) = (point % width, point / width);
        let bit = width * height - 1 - point;
        bytes[(bit / 8) as usize] |= u8::from(is_dark_on_card(x, y)) << (7 - bit % 8);
    }
    let (words, _) = bytes.as_chunks();
    std::array::from_fn(|word| u32::from_le_bytes(words[word]))
}

/// What the program asks of a device.
struct Request {
    port: u32,
    unit: u32,
    command: u32,
    answer: u32,
    words: Vec<u32>,
}

/// The list that the bus follows for `requests`.
fn list(requests: &[Request]) -> Vec<u32> {
    let mut list = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        let port = request.port;
        let size = request.words.len() as u32;
        let last = u32::from(index + 1 == requests.len());
        list.extend([
            size | port << 16 | last << 31,
            request.answer,
            request.command | (port << 6 | request.unit) << 8 | port << 22 | size << 24,
        ]);
        list.extend(&request.words);
    }
    list
}

/// A sound channel that repeats 100 samples of 16 bits, a square wave that the program makes,
/// at full strength on both sides.
const SOUND_CHANNEL: [u32; 18] = [
    0x4201, 0, 0, 99, 0x1F, 0x1F, 0, 0, 0, 0x0F00, 0x20, 0x1FF8, 0x1FF8, 0x1FF8, 0x1FF8, 0x1FF8, 0,
    0,
];

fn registers(region: Region) -> Vec<(u32, u32)> {
    /// The lines and the columns of the picture on a screen, and where it starts there.
    struct Timing {
        clock: u32,
        load: u32,
        control: u32,
        blank: u32,
        columns: u32,
        interrupt: u32,
        lines: u32,
        size: u32,
    }
    let timing = match region {
        // The lines one after the other, as a computer's screen has them.
        Region::America => Timing {
            clock: 0x0080_0000,
            load: 524 << 16 | 857,
            control: 0x100,
            blank: 40 << 16 | 520,
            columns: 126 << 16 | 837,
            interrupt: 520 << 16 | 40,
            lines: 40 << 16 | 40,
            size: 1 << 20 | 479 << 10 | 639,
        },
        // Every other line, then the others, as televisions in Europe have them.
        Region::Europe => Timing {
            clock: 0,
            load: 624 << 16 | 863,
            control: 0x190,
            blank: 44 << 16 | 620,
            columns: 141 << 16 | 843,
            interrupt: 310 << 16 | 21,
            lines: 45 << 16 | 46,
            size: 641 << 20 | 239 << 10 | 639,
        },
    };
    let graphics = [
        (0x008, 0),         // runs
        (0x020, 0x10_0000), // the shapes of the picture
        (0x02C, 0x0F_0000), // the parts it is cut into
        (0x030, 0x101),
        (0x044, 0x0D | timing.clock), // what the screen shows: 32 bits for each point
        (0x048, 5),                   // what is drawn: the same
        (0x04C, 320),
        (0x050, 0x20_0000),
        (0x054, 0x20_0000 + 4 * 640),
        (0x05C, timing.size),
        (0x060, 0x20_0000),
        (0x064, 0x20_0000),
        (0x068, 639 << 16),
        (0x06C, 479 << 16),
        (0x074, 0),
        (0x078, 0),
        (0x07C, 0x0027_DF77),
        (0x080, 7),
        (0x084, 0),
        (0x088, 0x3727_C5AC),
        (0x08C, 0x0110_0000), // what is behind every shape
        (0x0D0, timing.control),
        (0x0D8, timing.load),
        (0x0CC, timing.interrupt),
        (0x0DC, timing.blank),
        (0x0D4, timing.columns),
        (0x0EC, 0xA8),
        (0x0F0, timing.lines),
        (0x0E8, 0x0016_0000),
        (0x0F4, 0x400),
        (0x110, 0x0009_3F39),
        (0x11C, 0xFF),
        (0x124, 0), // where the shapes go, and how many parts there are
        (0x128, 0x10_0000),
        (0x12C, 0x0E_0000),
        (0x130, 0x18_0000),
        (0x13C, 14 << 16 | 19),
        (0x140, 1),
        (0x164, 0x2580),
    ];
    let black = [
        0xE000_0000,
        0x2080_0000,
        0,
        0,
        0,
        0x3727_C5AC,
        0xFF00_0000,
        0x4420_0000,
        0,
        0x3727_C5AC,
        0xFF00_0000,
        0,
        0x43F0_0000,
        0x3727_C5AC,
        0xFF00_0000,
    ];
    let mut registers: Vec<_> = graphics
        .into_iter()
        .map(|(at, value)| (0xA05F_8000 + at, value))
        .collect();
    registers.extend((0xA518_0000..).step_by(4).zip(black));
    registers.extend([
        (0xA05F_6C10, 0), // the bus of the controllers, which waits to be asked
        (0xA05F_6C14, 1),
        (0xA05F_6C80, 0xC350_0000),
        (0xA05F_6C8C, 0x6155_404F),
        (0xA070_2C00, 1), // the processor of the sound chip stays still
        (0xA070_2800, 0xF),
    ]);
    registers
}
