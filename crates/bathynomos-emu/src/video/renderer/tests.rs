//! The picture drawn on a headless OpenGL ES context and read back, against
//! the same filter worked out here.

use super::*;
use crate::video::headless::Headless;
use crate::video::pass::{Filter, Format, Target, Wrap};

/// The frame, and the picture it is drawn as: no whole number of times larger.
const FRAME: (u32, u32) = (16, 12);
const PICTURE: (u32, u32) = (77, 51);
/// A frame the core drew before, whose texture the next one takes.
const LARGER: (u32, u32) = (32, 24);

/// How far a pixel may be from its exact value, out of 255. OpenGL leaves the precision of
/// the filter to the driver, and Mesa's software renderer blends in 8 bits: a weight off by
/// 1/256 moves the value by less than 1, along each side, and so does what each of the two
/// blends in a row leaves out. It rounds on x86, and only cuts elsewhere, as on ARM. With
/// the colours of 5 or 6 bits widened to 8, the errors add up to less than 4 on this picture.
const PRECISION: f64 = 4.0;

/// A pixel in `format`, and the colour it stands for.
fn pixel(format: PixelFormat, x: u32, y: u32) -> (Vec<u8>, [f64; 3]) {
    let mixed = (x * 7919 + y * 104_729 + x * y * 31) % 65_521;
    let of = |value: u32, bits: u32| f64::from(value) / f64::from((1 << bits) - 1);
    let [blue, green, red] = [mixed & 31, mixed >> 5 & 31, mixed >> 10 & 31];
    match format {
        PixelFormat::Xrgb8888 => {
            let [b, g, r] = [blue * 8, green * 8, red * 8];
            (
                vec![b as u8, g as u8, r as u8, 0],
                [of(r, 8), of(g, 8), of(b, 8)],
            )
        }
        PixelFormat::Rgb565 => (
            ((red << 11 | green << 6 | blue) as u16)
                .to_le_bytes()
                .to_vec(),
            [of(red, 5), of(green * 2, 6), of(blue, 5)],
        ),
        PixelFormat::Xrgb1555 => (
            ((red << 10 | green << 5 | blue) as u16)
                .to_le_bytes()
                .to_vec(),
            [of(red, 5), of(green, 5), of(blue, 5)],
        ),
    }
}

/// Where the picture's pixel `at` reads the frame along one side, in texels
/// from the centre of the first.
fn source(at: u32, picture: u32, frame: u32, prescale: f64) -> f64 {
    let position = (f64::from(at) + 0.5) / f64::from(picture) * f64::from(frame);
    let centre = position.fract() - 0.5;
    let edge = 0.5 - 0.5 / prescale;
    position.floor() + (centre - centre.clamp(-edge, edge)) * prescale
}

fn expected(format: PixelFormat, x: u32, y: u32, prescale: (f64, f64)) -> [f64; 3] {
    let (u, v) = (
        source(x, PICTURE.0, FRAME.0, prescale.0),
        source(y, PICTURE.1, FRAME.1, prescale.1),
    );
    let at = |right: f64, down: f64| {
        let clamped = |position: f64, size: u32| position.clamp(0.0, f64::from(size - 1)) as u32;
        let column = clamped(u.floor() + right, FRAME.0);
        let row = clamped(v.floor() + down, FRAME.1);
        pixel(format, column, row).1
    };
    let (right, down) = (u - u.floor(), v - v.floor());
    let corners = [at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0)];
    let [a, b, c, d] = corners;
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * right;
        let bottom = c[i] + (d[i] - c[i]) * right;
        (top + (bottom - top) * down) * 255.0
    })
}

/// The picture of the frame in `format`, its bottom row first.
fn drawn(
    gl: &Rc<glow::Context>,
    format: PixelFormat,
    prescale: (f32, f32),
) -> anyhow::Result<Vec<u8>> {
    let mut renderer = Renderer::new(gl, FrameFormat::Memory(format))?;
    let white = vec![0xff; (LARGER.0 * LARGER.1) as usize * format.bytes_per_pixel()];
    let pixels: Vec<u8> = (0..FRAME.1)
        .flat_map(|y| (0..FRAME.0).flat_map(move |x| pixel(format, x, y).0))
        .collect();
    for ((width, height), pixels) in [(LARGER, &white), (FRAME, &pixels)] {
        let pitch = width as usize * format.bytes_per_pixel();
        renderer.upload(
            gl,
            &Frame {
                pixels,
                width,
                height,
                pitch,
                format,
            },
        )?;
    }
    let frame = renderer.latest().context("no frame")?;
    let mut picture = vec![0; (PICTURE.0 * PICTURE.1 * 4) as usize];
    // SAFETY: the context is current and the objects are its own.
    unsafe {
        let target = Target::new(gl, PICTURE, Format::Rgba8, Filter::Nearest, Wrap::Clamp)?;
        gl.bind_vertex_array(Some(renderer.vertex_array));
        target.bind();
        renderer
            .scene
            .draw(gl, frame.texture, frame.size, prescale, (1.0, 1.0));
        gl.read_pixels(
            0,
            0,
            PICTURE.0 as i32,
            PICTURE.1 as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut picture)),
        );
    }
    Ok(picture)
}

#[test]
fn every_format_is_filtered_the_same_up_to_the_edge_of_the_frame() -> anyhow::Result<()> {
    let headless = Headless::new()?;
    for format in [
        PixelFormat::Xrgb8888,
        PixelFormat::Rgb565,
        PixelFormat::Xrgb1555,
    ] {
        for prescale in [SOFT, (4.0, 4.0)] {
            let picture = drawn(&headless.gl, format, prescale)?;
            let (pixels, _) = picture.as_chunks::<4>();
            for (seen, index) in pixels.iter().zip(0..) {
                let (x, y) = (index % PICTURE.0, PICTURE.1 - 1 - index / PICTURE.0);
                let wanted = expected(format, x, y, (f64::from(prescale.0), f64::from(prescale.1)));
                for (seen, wanted) in seen.iter().zip(wanted) {
                    assert!(
                        (f64::from(*seen) - wanted).abs() < PRECISION,
                        "{format:?} at {x}, {y}, prescale {prescale:?}: {seen}, not {wanted:.1}"
                    );
                }
            }
        }
    }
    Ok(())
}
