//! A triangle in the middle of the television, drawn by programs for the graphics processor
//! rather than by a function of the system.

use crate::game::{Data, Room};
use crate::powerpc::{Assembler, F1, F2, F3, F4, F5, F6, R3, R4, R5, R6, R7, R8};

/// The colour of the triangle.
pub const TRIANGLE: [u8; 3] = [102, 153, 255];

/// The three corners, from -1 to 1 on each side of the picture, and their colour, whose first
/// part the program for the pixels doubles.
const CORNERS: [[f32; 2]; 3] = [[-0.5, -0.5], [0.5, -0.5], [0.0, 0.5]];
const COLOUR: [f32; 4] = [0.2, 0.6, 1.0, 1.0];
const CORNER_SIZE: u32 = 6 * 4;

const VERTEX_SHADER: usize = 0x134;
const PIXEL_SHADER: usize = 0xE8;
const FETCH_SHADER: usize = 0x20;

// The kinds of instructions that direct a program, and where an export goes.
const CALL_FETCH: u32 = 0x13;
const EXPORT_LAST: u32 = 0x28;
const COMPUTE: u32 = 8 << 26;
const TO_PIXEL: u32 = 0;
const TO_POSITION: u32 = 1 << 13 | 60;
const TO_PIXEL_SHADER: u32 = 2 << 13;
const LAST: u32 = 1 << 21;
const IN_ORDER: u32 = 1 << 31;

/// Exports the parts `parts` of the register `from`: 0 to 3 are its own, 4 is 0 and 5 is 1.
fn export(to: u32, from: u32, parts: [u32; 4], flags: u32) -> [u32; 2] {
    let parts = parts
        .iter()
        .enumerate()
        .fold(0, |all, (at, part)| all | part << (3 * at));
    [
        to | from << 15,
        parts | EXPORT_LAST << 23 | IN_ORDER | flags,
    ]
}

/// A program, as the graphics processor reads it: the least significant byte first.
fn program(data: &mut Data, instructions: &[[u32; 2]]) -> (u32, u32) {
    let words = instructions.as_flattened();
    let content: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    (data.add_at(&content, 256), content.len() as u32)
}

pub struct Triangle {
    vertex_shader: u32,
    vertex_program: u32,
    pixel_shader: u32,
    pixel_program: u32,
    fetch_shader: u32,
    fetch_program: u32,
    attributes: u32,
    corners: u32,
    numbers: u32,
}

impl Triangle {
    pub fn new(data: &mut Data, room: &mut Room) -> Triangle {
        let (vertex_program, vertex_size) = program(
            data,
            &[
                [0, CALL_FETCH << 23 | IN_ORDER],
                export(TO_POSITION, 1, [0, 1, 4, 5], 0),
                export(TO_PIXEL_SHADER, 2, [0, 1, 2, 3], LAST),
            ],
        );
        let (pixel_program, pixel_size) = program(
            data,
            &[
                [2, COMPUTE | IN_ORDER], // the instruction at the end
                export(TO_PIXEL, 0, [0, 1, 2, 3], LAST),
                [1 << 31, 1 << 4], // r0.x = r0.x + r0.x
            ],
        );

        let mut vertex_shader = [0; VERTEX_SHADER / 4];
        vertex_shader[0] = 3 | 1 << 8; // registers, and depth of the calls
        vertex_shader[3] = 1; // outputs, with the number of each
        vertex_shader[4..14].fill(0xFFFF_FFFF);
        vertex_shader[4] = 0xFFFF_FF00;
        vertex_shader[16] = 2; // inputs, with the number of each
        vertex_shader[17..49].fill(0xFF);
        vertex_shader[17] = 0;
        vertex_shader[18] = 1;
        vertex_shader[50] = 14;
        vertex_shader[51] = 16;
        vertex_shader[52] = vertex_size;

        let mut pixel_shader = [0; PIXEL_SHADER / 4];
        pixel_shader[0] = 1; // registers
        pixel_shader[1] = 2; // one colour
        pixel_shader[2] = 1 | 1 << 28; // one input, in perspective
        pixel_shader[4] = 1;
        pixel_shader[37] = 0xF; // all the parts of the first picture
        pixel_shader[38] = 1;
        pixel_shader[41] = pixel_size;

        let corners: Vec<f32> = CORNERS
            .iter()
            .flat_map(|corner| corner.iter().chain(&COLOUR).copied())
            .collect();
        let corners: Vec<u32> = corners.into_iter().map(f32::to_bits).collect();
        Triangle {
            vertex_shader: data.words(&vertex_shader),
            vertex_program,
            pixel_shader: data.words(&pixel_shader),
            pixel_program,
            fetch_shader: data.words(&[0; FETCH_SHADER / 4]),
            fetch_program: room.take(0x100),
            // Input, buffer, place, kind of numbers, one for each corner, 0, parts, order of bytes.
            attributes: data.words(&[
                0,
                0,
                0,
                0x80D,
                0,
                0,
                0x0001_0405,
                3, //
                1,
                0,
                8,
                0x813,
                0,
                0,
                0x0001_0203,
                3,
            ]),
            corners: data.words(&corners),
            numbers: data.words(&[0.0, 1.0, 1280.0, 720.0].map(f32::to_bits)),
        }
    }

    /// Completes what the programs are described with.
    pub fn prepare(&self, a: &mut Assembler) {
        for (shader, at, program) in [
            (self.vertex_shader, 0xD4, self.vertex_program),
            (self.pixel_shader, 0xA8, self.pixel_program),
        ] {
            a.address(R3, shader);
            a.address(R4, program);
            a.store(R4, at, R3);
        }
        a.address(R3, self.fetch_shader);
        a.address(R4, self.fetch_program);
        a.li(R5, 2);
        a.address(R6, self.attributes);
        a.li(R7, 0);
        a.li(R8, 0);
        a.call("gx2", "GX2InitFetchShaderEx");
    }

    /// Draws it in the picture described at `buffer`, of the size of the television.
    pub fn draw(&self, a: &mut Assembler, buffer: u32) {
        a.address(R3, buffer);
        a.li(R4, 0);
        a.call("gx2", "GX2SetColorBuffer");
        a.address(R3, self.numbers);
        for (to, at) in [(F1, 0), (F2, 0), (F3, 8), (F4, 12), (F5, 0), (F6, 4)] {
            a.load_single(to, at, R3);
        }
        a.call("gx2", "GX2SetViewport");
        a.li(R3, 0);
        a.li(R4, 0);
        a.li(R5, 1280);
        a.li(R6, 720);
        a.call("gx2", "GX2SetScissor");
        a.li(R3, 0);
        a.li(R4, 0);
        a.li(R5, 7);
        a.call("gx2", "GX2SetDepthOnlyControl");
        for (function, shader) in [
            ("GX2SetFetchShader", self.fetch_shader),
            ("GX2SetVertexShader", self.vertex_shader),
            ("GX2SetPixelShader", self.pixel_shader),
        ] {
            a.address(R3, shader);
            a.call("gx2", function);
        }
        a.li(R3, 0);
        a.li(R4, (CORNER_SIZE * 3) as i16);
        a.li(R5, CORNER_SIZE as i16);
        a.address(R6, self.corners);
        a.call("gx2", "GX2SetAttribBuffer");
        a.li(R3, 4); // triangles
        a.li(R4, 3);
        a.li(R5, 0);
        a.li(R6, 1);
        a.call("gx2", "GX2DrawEx");
    }
}
