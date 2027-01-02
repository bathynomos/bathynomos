//! Which picture to ask a computer for: one that the console decodes, as large as its window.

use bathynomos_decoder::Gpu;

use crate::source::{Codec, Settings};

/// Most pictures in a second.
const RATE: u16 = 60;
/// The picture that a processor decodes, always in H.264.
const ON_PROCESSOR: (u32, u32) = (1280, 720);
/// Parts of a picture that as many threads of the processor decode at once.
const SLICES: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub size: (u16, u16),
    /// Those that the GPU decodes at this size.
    pub on_gpu: Vec<Codec>,
}

impl Plan {
    pub fn new(gpu: Option<&Gpu>, window: (u32, u32)) -> Self {
        let decoded: Vec<_> = [Codec::Av1, Codec::Hevc, Codec::H264]
            .into_iter()
            .filter_map(|codec| Some((codec, gpu?.largest(decoder(codec))?)))
            .collect();
        Self::among(&decoded, window)
    }

    /// The same, from the largest picture that the GPU decodes with each codec.
    fn among(decoded: &[(Codec, (u32, u32))], window: (u32, u32)) -> Self {
        let size = decoded
            .iter()
            .map(|&(_, largest)| within(window, largest))
            .max()
            .unwrap_or(ON_PROCESSOR);
        // Two pixels each way share their colour.
        let even = |length: u32| u16::try_from(length).unwrap_or(u16::MAX) & !1;
        Self {
            size: (even(size.0), even(size.1)),
            on_gpu: decoded
                .iter()
                .filter(|(_, largest)| size.0 <= largest.0 && size.1 <= largest.1)
                .map(|&(codec, _)| codec)
                .collect(),
        }
    }

    pub fn settings(&self, refresh_rate: Option<f64>, bit_rate: u32) -> Settings {
        let mut codecs = self.on_gpu.clone();
        // Every computer encodes it, and the processor decodes it for a GPU that does not.
        let h264_on_gpu = codecs.contains(&Codec::H264);
        if !h264_on_gpu {
            codecs.push(Codec::H264);
        }
        Settings {
            width: self.size.0,
            height: self.size.1,
            rate: rate(refresh_rate),
            bit_rate,
            codecs,
            slices: if h264_on_gpu { 1 } else { SLICES },
        }
    }
}

/// Pictures in a second for a display.
pub fn rate(refresh_rate: Option<f64>) -> u16 {
    refresh_rate.map_or(RATE, |rate| rate.round().clamp(1.0, f64::from(RATE)) as u16)
}

/// `size`, or the largest of the same shape that `largest` holds.
fn within((width, height): (u32, u32), largest: (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(largest.0) / f64::from(width))
        .min(f64::from(largest.1) / f64::from(height))
        .min(1.0);
    let scaled = |length| (f64::from(length) * scale) as u32;
    (scaled(width), scaled(height))
}

pub fn decoder(codec: Codec) -> bathynomos_decoder::Codec {
    match codec {
        Codec::H264 => bathynomos_decoder::Codec::H264,
        Codec::Hevc => bathynomos_decoder::Codec::Hevc,
        Codec::Av1 => bathynomos_decoder::Codec::Av1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: (u32, u32) = (1920, 1080);
    const UHD: (u32, u32) = (3840, 2160);

    #[test]
    fn the_picture_is_that_of_the_window_where_the_gpu_decodes_it() {
        let decoded = [
            (Codec::Av1, (8192, 8192)),
            (Codec::Hevc, (8192, 8192)),
            (Codec::H264, (4096, 2048)),
        ];
        let plan = Plan::among(&decoded, HD);
        assert_eq!(plan.size, (1920, 1080));
        assert_eq!(plan.on_gpu, [Codec::Av1, Codec::Hevc, Codec::H264]);
        assert_eq!(plan.settings(None, 1).slices, 1);

        let plan = Plan::among(&decoded, UHD);
        assert_eq!(plan.size, (3840, 2160));
        assert_eq!(plan.on_gpu, [Codec::Av1, Codec::Hevc]);
        let settings = plan.settings(None, 1);
        assert_eq!(settings.codecs, [Codec::Av1, Codec::Hevc, Codec::H264]);
        assert_eq!(settings.slices, SLICES);
    }

    #[test]
    fn the_picture_is_no_larger_than_what_is_decoded() {
        let plan = Plan::among(&[(Codec::H264, (2047, 2048))], UHD);
        assert_eq!(plan.size, (2046, 1150));
        assert_eq!(plan.on_gpu, [Codec::H264]);
        let plan = Plan::among(&[], UHD);
        assert_eq!(plan.size, (1280, 720));
        assert_eq!(plan.settings(None, 1).codecs, [Codec::H264]);
    }

    #[test]
    fn the_rate_is_that_of_the_display_up_to_sixty() {
        for (refresh_rate, expected) in [
            (None, 60),
            (Some(59.94), 60),
            (Some(50.0), 50),
            (Some(143.9), 60),
        ] {
            assert_eq!(rate(refresh_rate), expected);
        }
    }
}
