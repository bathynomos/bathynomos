//! The Wii U test game.
//!
//! At start it looks for its file among the saves of the player: when the file holds the
//! signature the television takes the colour [`AGAIN`], otherwise the game writes it and the
//! television takes the colour [`FIRST`]. The other two parts of that colour are the buttons,
//! and the colour of the GamePad is where it is touched. With ZL held, X opens the keyboard of
//! the console and Y one of its messages, whose answer replaces the first part of the colour
//! of the television; + ends the game and - makes it fail. A [triangle](crate::triangle) is in
//! the middle of the television.

use crate::executable;
use crate::powerpc::{
    Assembler, F0, F1, F2, F3, F4, F5, Program, R0, R3, R4, R5, R6, R7, R8, R9, R10, Reg, S0, S1,
    S2, S3, SP, When,
};
use crate::triangle::Triangle;

/// The number that tells the game apart: one of a program that nobody publishes.
pub const TITLE: u64 = 0x0005_0000_1048_5254;

/// What the game writes in its save, and the file that it writes it in.
pub const SIGNATURE: [u8; 4] = *b"HRTH";
pub const SAVE_FILE: &str = "hearth.bin";

/// The red of the television in a first run, and in one that finds the save.
pub const FIRST: u8 = 0x40;
pub const AGAIN: u8 = 0xC0;

/// The blue of the GamePad while it is touched; it is 0 otherwise.
pub const TOUCHED: u8 = 0xFF;

/// The buttons, by their bit in the green and then the blue of the television.
pub const BUTTONS: [(&str, u16); 14] = [
    ("a", 0x8000),
    ("b", 0x4000),
    ("x", 0x2000),
    ("y", 0x1000),
    ("left", 0x0800),
    ("right", 0x0400),
    ("up", 0x0200),
    ("down", 0x0100),
    ("zl", ZL),
    ("zr", 0x0040),
    ("l", 0x0020),
    ("r", 0x0010),
    ("+", 0x0008),
    ("-", 0x0004),
];
const ZL: u16 = 0x0080;

/// What to hold for the keyboard, a message, the end of the game and its failure.
pub const KEYBOARD: u16 = ZL | 0x2000;
pub const DIALOG: u16 = ZL | 0x1000;
pub const QUIT: u16 = ZL | 0x0008;
pub const CRASH: u16 = ZL | 0x0004;

/// The tones, in hertz: the console plays at 32 kHz.
pub const TV_TONE: u32 = 32_000 / TV_PERIOD as u32;
pub const PAD_TONE: u32 = 32_000 / PAD_PERIOD as u32;
const TV_PERIOD: usize = 64;
const PAD_PERIOD: usize = 16;

/// The high half of an address where the console has nothing.
const NO_MEMORY: u16 = 0x6000;

/// What the data that are not in the file are aligned to.
pub const PAGE: u32 = 0x1000;

/// The memory that the game asks for after its data.
pub struct Room {
    next: u32,
}

impl Room {
    pub fn take(&mut self, size: u32) -> u32 {
        let at = self.next;
        self.next = (at + size).next_multiple_of(PAGE);
        at
    }
}

/// Initial data, by place.
#[derive(Default)]
pub struct Data(Vec<u8>);

impl Data {
    fn add(&mut self, content: &[u8]) -> u32 {
        self.add_at(content, 64)
    }

    /// Adds `content` at a multiple of `alignment`.
    pub fn add_at(&mut self, content: &[u8], alignment: usize) -> u32 {
        self.0.resize(self.0.len().next_multiple_of(alignment), 0);
        let at = self.0.len() as u32;
        self.0.extend(content);
        at
    }

    pub fn words(&mut self, words: &[u32]) -> u32 {
        let content: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        self.add(&content)
    }

    fn text(&mut self, text: &str) -> u32 {
        self.add(&[text.as_bytes(), &[0]].concat())
    }

    /// Text of the functions that show it, in 16 bits.
    fn wide_text(&mut self, text: &str) -> u32 {
        let units = text.encode_utf16().chain([0]);
        let content: Vec<u8> = units.flat_map(u16::to_be_bytes).collect();
        self.add(&content)
    }

    /// A period of a square wave of 16 bits.
    fn tone(&mut self, period: usize) -> u32 {
        let half = [0x2000_i16.to_be_bytes(), (-0x2000_i16).to_be_bytes()]
            .map(|sample| sample.repeat(period / 2));
        self.add(&half.concat())
    }
}

/// A screen: where its picture and what it takes on the way to the screen are.
struct Screen {
    /// The description of its picture, and where the picture is from there.
    buffer: u32,
    picture: u32,
    scan: u32,
    scan_size: u32,
    /// As the functions of the graphics library number the two.
    target: i16,
    mode: i16,
}

const COLOUR_BUFFER: usize = 0x9C;
const PICTURE_AT: i16 = 0x24;
/// Eight bits for each of the four parts of a colour.
const FORMAT: u32 = 0x1A;

fn screen(data: &mut Data, room: &mut Room, size: (u32, u32), target: i16, mode: i16) -> Screen {
    let (width, height) = size;
    let mut words = [0; COLOUR_BUFFER / 4];
    words[0] = 1; // a picture of two dimensions
    words[1] = width;
    words[2] = height;
    words[3] = 1;
    words[4] = 1;
    words[5] = FORMAT;
    words[7] = 2; // for the graphics processor to draw in
    words[12] = 4; // in tiles, as games have it
    words[31] = 1;
    let picture = room.take(width.next_multiple_of(128) * height.next_multiple_of(64) * 4);
    let scan_size = width.next_multiple_of(128) * height * 4 * 2;
    Screen {
        buffer: data.words(&words),
        picture,
        scan: room.take(scan_size),
        scan_size,
        target,
        mode,
    }
}

/// The program, its data, and how much memory follows them.
fn game() -> anyhow::Result<(Program, Vec<u8>, u32)> {
    let mut data = Data::default();
    let mut room = Room {
        next: 16 * PAGE, // after the data
    };
    let screens = [
        screen(&mut data, &mut room, (1280, 720), 1, 3),
        screen(&mut data, &mut room, (854, 480), 4, 1),
    ];
    let state = data.words(&[u32::from(FIRST), 0]);
    let mut a = Assembler::default();
    a.store_with_update(SP, -0x60, SP);

    let context = room.take(0xA100);
    let triangle = Triangle::new(&mut data, &mut room);
    graphics(&mut a, &screens, context);
    triangle.prepare(&mut a);
    let files = Files {
        client: room.take(0x1700),
        block: room.take(0xA80),
    };
    save(&mut a, &mut data, &files, state);
    tones(&mut a, &mut data);

    let status = room.take(0xAC);
    let keyboard = Keyboard::new(&mut data, &mut room);
    let dialog = Dialog::new(&mut data, &mut room);
    let numbers = data.add(
        &[
            0x4330_0000_0000_0000_u64.to_be_bytes().as_slice(),
            &(1.0_f32 / 255.0).to_be_bytes(),
            &1.0_f32.to_be_bytes(),
        ]
        .concat(),
    );

    // Each picture: S0 is what the GamePad tells, S1 the state of the game.
    a.address(S0, status);
    a.address(S1, state);
    let frame = a.here();
    a.li(R3, 0);
    a.mr(R4, S0);
    a.li(R5, 1);
    a.addi(R6, SP, 0x10);
    a.call("vpad", "VPADRead");

    a.load(S3, 0, S0);
    for (buttons, act) in [
        (KEYBOARD, Action::Keyboard),
        (DIALOG, Action::Dialog),
        (QUIT, Action::Quit),
        (CRASH, Action::Crash),
    ] {
        let next = a.label();
        a.andi(R0, S3, 0xFFFF);
        a.ori(R4, R0, 0);
        a.li(R5, 0);
        a.ori(R5, R5, buttons);
        a.compare_registers(R4, R5);
        a.branch_when(When::Different, next);
        match act {
            Action::Keyboard => keyboard.open(&mut a, &files, S1),
            Action::Dialog => dialog.open(&mut a, &files, S1),
            Action::Quit => {
                a.li(R3, 0);
                a.call("coreinit", "exit");
            }
            Action::Crash => {
                a.lis(R3, NO_MEMORY);
                a.store(R3, 0, R3);
            }
        }
        a.bind(next);
    }
    keyboard.follow(&mut a, S1);
    dialog.follow(&mut a, S0, S1);

    // The television: the state and the buttons.
    a.load(R3, 0, S1);
    a.byte_at(R4, S3, 8);
    a.byte_at(R5, S3, 0);
    fill(&mut a, &screens[0], numbers);
    a.address(R3, context);
    a.call("gx2", "GX2SetContextState");
    triangle.draw(&mut a, screens[0].buffer);
    show(&mut a, &screens[0]);

    // The GamePad: where it is touched, whose coordinates have twelve bits.
    let away = a.label();
    a.load_half(S2, 0x52, S0);
    a.load_half(R4, 0x54, S0);
    a.load_half(R5, 0x56, S0);
    a.byte_at(R3, S2, 4);
    a.byte_at(R4, R4, 4);
    a.compare(R5, 0);
    a.li(R5, 0);
    a.branch_when(When::Equal, away);
    a.li(R5, TOUCHED.into());
    a.bind(away);
    fill(&mut a, &screens[1], numbers);
    show(&mut a, &screens[1]);

    a.call("gx2", "GX2SwapScanBuffers");
    a.call("gx2", "GX2Flush");
    a.call("gx2", "GX2WaitForVsync");
    a.branch(frame);

    let end = room.next;
    let start = (data.0.len() as u32).next_multiple_of(PAGE);
    anyhow::ensure!(start <= 16 * PAGE, "the data take the place of the memory");
    Ok((a.assemble()?, data.0, end - start))
}

enum Action {
    Keyboard,
    Dialog,
    Quit,
    Crash,
}

fn wide(a: &mut Assembler, to: Reg, value: u32) {
    a.lis(to, (value >> 16) as u16);
    a.ori(to, to, value as u16);
}

fn graphics(a: &mut Assembler, screens: &[Screen; 2], context: u32) {
    a.li(R3, 0);
    a.call("gx2", "GX2Init");
    for (screen, function) in screens.iter().zip(["GX2SetTVBuffer", "GX2SetDRCBuffer"]) {
        a.address(R3, screen.scan);
        wide(a, R4, screen.scan_size);
        a.li(R5, screen.mode);
        a.li(R6, FORMAT as i16);
        a.li(R7, 2);
        a.call("gx2", function);
    }
    a.address(R3, context);
    a.li(R4, 1);
    a.call("gx2", "GX2SetupContextStateEx");
    a.address(R3, context);
    a.call("gx2", "GX2SetContextState");
    for screen in screens {
        a.address(R3, screen.buffer);
        a.address(R4, screen.picture);
        a.store(R4, PICTURE_AT, R3);
        a.call("gx2", "GX2CalcSurfaceSizeAndAlignment");
        a.address(R3, screen.buffer);
        a.call("gx2", "GX2InitColorBufferRegs");
    }
}

/// Fills the picture of a screen with the colour whose parts are the bytes in r3 to r5.
fn fill(a: &mut Assembler, screen: &Screen, numbers: u32) {
    // A whole number becomes the end of a number of 64 bits whose start is known.
    a.address(R6, numbers);
    a.lis(R7, 0x4330);
    a.load_double(F0, 0, R6);
    a.load_single(F5, 8, R6);
    for (part, to) in [(R3, F1), (R4, F2), (R5, F3)] {
        a.store(R7, 0x18, SP);
        a.store(part, 0x1C, SP);
        a.load_double(to, 0x18, SP);
        a.subtract_floats(to, to, F0);
        a.multiply_floats(to, to, F5);
    }
    a.load_single(F4, 12, R6);
    a.address(R3, screen.buffer);
    a.call("gx2", "GX2ClearColor");
}

fn show(a: &mut Assembler, screen: &Screen) {
    a.address(R3, screen.buffer);
    a.li(R4, screen.target);
    a.call("gx2", "GX2CopyColorBufferToScanBuffer");
}

/// What the functions on files work with.
struct Files {
    client: u32,
    block: u32,
}

/// Looks for the save, and writes it when there is none.
fn save(a: &mut Assembler, data: &mut Data, files: &Files, state: u32) {
    let path = data.text(SAVE_FILE);
    let modes = ["r", "w"].map(|mode| data.text(mode));
    let signature = data.add(&SIGNATURE);
    let found = data.words(&[0; 16]);
    let handle = data.words(&[0]);

    a.call("coreinit", "FSInit");
    a.address(R3, files.client);
    a.li(R4, -1);
    a.call("coreinit", "FSAddClient");
    a.address(R3, files.block);
    a.call("coreinit", "FSInitCmdBlock");
    a.call("nn_save", "SAVEInit");
    a.li(R3, i16::from(SLOT));
    a.call("nn_save", "SAVEInitSaveDir");

    let open = |a: &mut Assembler, mode: u32| {
        a.address(R3, files.client);
        a.address(R4, files.block);
        a.li(R5, SLOT.into());
        a.address(R6, path);
        a.address(R7, mode);
        a.address(R8, handle);
        a.li(R9, -1);
        a.call("nn_save", "SAVEOpenFile");
    };
    let transfer = |a: &mut Assembler, function: &'static str, memory: u32| {
        a.address(R3, files.client);
        a.address(R4, files.block);
        a.address(R5, memory);
        a.li(R6, 1);
        a.li(R7, SIGNATURE.len() as i16);
        a.address(R8, handle);
        a.load(R8, 0, R8);
        a.li(R9, 0);
        a.li(R10, -1);
        a.call("coreinit", function);
    };
    let close = |a: &mut Assembler| {
        a.address(R3, files.client);
        a.address(R4, files.block);
        a.address(R5, handle);
        a.load(R5, 0, R5);
        a.li(R6, -1);
        a.call("coreinit", "FSCloseFile");
    };

    let [first, done] = [a.label(), a.label()];
    open(a, modes[0]);
    a.compare(R3, 0);
    a.branch_when(When::Different, first);
    transfer(a, "FSReadFile", found);
    close(a);
    a.address(R3, found);
    a.load(R3, 0, R3);
    a.address(R4, signature);
    a.load(R4, 0, R4);
    a.compare_registers(R3, R4);
    a.branch_when(When::Different, first);
    a.li(R3, AGAIN.into());
    a.address(R4, state);
    a.store(R3, 0, R4);
    a.branch(done);

    a.bind(first);
    open(a, modes[1]);
    transfer(a, "FSWriteFile", signature);
    close(a);
    a.address(R3, files.client);
    a.address(R4, files.block);
    a.li(R5, SLOT.into());
    a.li(R6, -1);
    a.call("nn_save", "SAVEFlushQuota");
    a.bind(done);
}

/// The first player of the console.
const SLOT: u8 = 1;

/// Starts a tone on each of the two devices, which goes on for ever.
fn tones(a: &mut Assembler, data: &mut Data) {
    a.call("snd_core", "AXInit");
    for (device, period) in [(0, TV_PERIOD), (1, PAD_PERIOD)] {
        let samples = data.tone(period);
        let volume = data.add(&[0x80, 0, 0, 0]);
        // Left and right at full volume, in the first of the four buses.
        let mut mix = [0; 6 * 4];
        mix[0] = 0x8000_0000;
        mix[4] = 0x8000_0000;
        let mix = data.words(&mix);
        let offsets = data.words(&[0x000A_0001, 0, period as u32 - 1, 0, 0]);
        a.address(R3, offsets);
        a.address(R4, samples);
        a.store(R4, 0x10, R3);

        a.li(R3, 31);
        a.li(R4, 0);
        a.li(R5, 0);
        a.call("snd_core", "AXAcquireVoice");
        a.mr(S0, R3);
        a.call("snd_core", "AXVoiceBegin");
        a.mr(R3, S0);
        a.li(R4, 0);
        a.call("snd_core", "AXSetVoiceType");
        a.mr(R3, S0);
        a.address(R4, volume);
        a.call("snd_core", "AXSetVoiceVe");
        a.mr(R3, S0);
        a.li(R4, device);
        a.li(R5, 0);
        a.address(R6, mix);
        a.call("snd_core", "AXSetVoiceDeviceMix");
        a.mr(R3, S0);
        a.address(R4, offsets);
        a.call("snd_core", "AXSetVoiceOffsets");
        a.mr(R3, S0);
        a.li(R4, 0);
        a.call("snd_core", "AXSetVoiceSrcType");
        a.mr(R3, S0);
        a.li(R4, 1);
        a.call("snd_core", "AXSetVoiceState");
        a.mr(R3, S0);
        a.call("snd_core", "AXVoiceEnd");
    }
}

/// Which part of the console the game waits for, in the second word of its state.
const NOTHING: i16 = 0;
const FOR_KEYBOARD: i16 = 1;
const FOR_DIALOG: i16 = 2;
const WAITS_AT: i16 = 4;

/// The keyboard of the console.
struct Keyboard {
    work: u32,
    argument: u32,
}

impl Keyboard {
    fn new(data: &mut Data, room: &mut Room) -> Keyboard {
        let mut argument = [0; 0xD4 / 4];
        argument[0xC8 / 4] = 0;
        argument[0xD0 / 4] = 8; // characters at most
        Keyboard {
            work: room.take(0x20_0000),
            argument: data.words(&argument),
        }
    }

    fn open(&self, a: &mut Assembler, files: &Files, state: Reg) {
        let open = a.label();
        a.load(R3, WAITS_AT, state);
        a.compare(R3, NOTHING);
        a.branch_when(When::Different, open);
        a.address(R3, self.work);
        a.li(R4, 2);
        a.li(R5, 0);
        a.address(R6, files.client);
        a.call(
            "swkbd",
            "SwkbdCreate__3RplFPUcQ3_2nn5swkbd10RegionTypeUiP8FSClient",
        );
        a.address(R3, self.argument);
        a.call(
            "swkbd",
            "SwkbdAppearInputForm__3RplFRCQ3_2nn5swkbd9AppearArg",
        );
        a.li(R3, FOR_KEYBOARD);
        a.store(R3, WAITS_AT, state);
        a.bind(open);
    }

    /// Takes the first character that was typed, once the player is done.
    fn follow(&self, a: &mut Assembler, state: Reg) {
        let done = a.label();
        a.load(R3, WAITS_AT, state);
        a.compare(R3, FOR_KEYBOARD);
        a.branch_when(When::Different, done);
        a.li(R3, 0);
        a.call("swkbd", "SwkbdIsDecideOkButton__3RplFPb");
        a.compare(R3, 0);
        a.branch_when(When::Equal, done);
        a.call("swkbd", "SwkbdGetInputFormString__3RplFv");
        a.load_half(R3, 0, R3);
        a.store(R3, 0, state);
        a.call("swkbd", "SwkbdDisappearInputForm__3RplFv");
        a.li(R3, NOTHING);
        a.store(R3, WAITS_AT, state);
        a.bind(done);
    }
}

/// The messages of the console, with their two answers.
struct Dialog {
    work: u32,
    argument: u32,
    texts: [u32; 4],
}

impl Dialog {
    fn new(data: &mut Data, room: &mut Room) -> Dialog {
        let mut argument = [0; 0x2C / 4];
        argument[0] = 3; // a text and two answers
        Dialog {
            work: room.take(0x1_0000),
            argument: data.words(&argument),
            texts: ["The answer is a colour.", "Left", "Right", "Hearth"]
                .map(|text| data.wide_text(text)),
        }
    }

    fn open(&self, a: &mut Assembler, files: &Files, state: Reg) {
        let open = a.label();
        a.load(R3, WAITS_AT, state);
        a.compare(R3, NOTHING);
        a.branch_when(When::Different, open);
        a.address(R3, self.work);
        a.li(R4, 2);
        a.li(R5, 1);
        a.address(R6, files.client);
        a.call(
            "erreula",
            "ErrEulaCreate__3RplFPUcQ3_2nn7erreula10RegionTypeQ3_2nn7erreula8LangTypeP8FSClient",
        );
        a.address(R3, self.argument);
        for (index, text) in self.texts.iter().enumerate() {
            a.address(R4, *text);
            a.store(R4, 0x18 + 4 * index as i16, R3);
        }
        a.call(
            "erreula",
            "ErrEulaAppearError__3RplFRCQ3_2nn7erreula9AppearArg",
        );
        a.li(R3, FOR_DIALOG);
        a.store(R3, WAITS_AT, state);
        a.bind(open);
    }

    /// Takes the first letter of the answer.
    fn follow(&self, a: &mut Assembler, status: Reg, state: Reg) {
        let [done, right] = [a.label(), a.label()];
        a.load(R3, WAITS_AT, state);
        a.compare(R3, FOR_DIALOG);
        a.branch_when(When::Different, done);
        a.mr(R3, status);
        a.call(
            "erreula",
            "ErrEulaCalc__3RplFRCQ3_2nn7erreula14ControllerInfo",
        );
        a.call("erreula", "ErrEulaIsDecideSelectButtonError__3RplFv");
        a.compare(R3, 0);
        a.branch_when(When::Equal, done);
        a.call("erreula", "ErrEulaIsDecideSelectLeftButtonError__3RplFv");
        a.compare(R3, 0);
        a.li(R3, i16::from(b'R'));
        a.branch_when(When::Equal, right);
        a.li(R3, i16::from(b'L'));
        a.bind(right);
        a.store(R3, 0, state);
        a.call("erreula", "ErrEulaDisappearError__3RplFv");
        a.li(R3, NOTHING);
        a.store(R3, WAITS_AT, state);
        a.bind(done);
    }
}

pub fn program() -> anyhow::Result<Vec<u8>> {
    let (program, data, free) = game()?;
    Ok(executable::of(&program, &data, free))
}

/// The files of the game, as the console installs them.
pub fn files() -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    let folder = format!("{TITLE:016x}_v0");
    let app = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <app type=\"complex\" access=\"777\">\n\
         <version type=\"unsignedInt\" length=\"4\">16</version>\n\
         <os_version type=\"hexBinary\" length=\"8\">000500101000400A</os_version>\n\
         <title_id type=\"hexBinary\" length=\"8\">{TITLE:016X}</title_id>\n\
         <title_version type=\"hexBinary\" length=\"2\">0000</title_version>\n\
         <sdk_version type=\"unsignedInt\" length=\"4\">21204</sdk_version>\n\
         <app_type type=\"hexBinary\" length=\"4\">80000000</app_type>\n\
         <group_id type=\"hexBinary\" length=\"4\">00004852</group_id>\n\
         </app>\n"
    );
    let cos = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <app type=\"complex\" access=\"777\">\n\
         <version type=\"unsignedInt\" length=\"4\">20</version>\n\
         <argstr type=\"string\" length=\"4096\">hearth.rpx</argstr>\n\
         <max_size type=\"hexBinary\" length=\"4\">40000000</max_size>\n\
         <max_codesize type=\"hexBinary\" length=\"4\">00800000</max_codesize>\n\
         </app>\n";
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <menu type=\"complex\" access=\"777\">\n\
         <product_code type=\"string\" length=\"32\">WUP-N-HRTE</product_code>\n\
         <company_code type=\"string\" length=\"8\">0000</company_code>\n\
         <title_version type=\"hexBinary\" length=\"4\">00000000</title_version>\n\
         <title_id type=\"hexBinary\" length=\"8\">{TITLE:016X}</title_id>\n\
         <group_id type=\"hexBinary\" length=\"4\">00004852</group_id>\n\
         <region type=\"hexBinary\" length=\"4\">00000007</region>\n\
         <common_save_size type=\"hexBinary\" length=\"8\">0000000000100000</common_save_size>\n\
         <account_save_size type=\"hexBinary\" length=\"8\">0000000000100000</account_save_size>\n\
         <longname_en type=\"string\" length=\"512\">Hearth test</longname_en>\n\
         <shortname_en type=\"string\" length=\"256\">Hearth test</shortname_en>\n\
         <publisher_en type=\"string\" length=\"256\">Hearth</publisher_en>\n\
         </menu>\n"
    );
    Ok(vec![
        (format!("{folder}/code/hearth.rpx"), program()?),
        (format!("{folder}/code/app.xml"), app.into_bytes()),
        (format!("{folder}/code/cos.xml"), cos.into()),
        (format!("{folder}/meta/meta.xml"), meta.into_bytes()),
        (format!("{folder}/content/readme.txt"), b"Hearth".to_vec()),
    ])
}
