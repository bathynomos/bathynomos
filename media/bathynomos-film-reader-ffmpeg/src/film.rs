//! The film that is the standard input.

use std::io;

use bathynomos_film_reader::About;
use ffmpeg_next::ffi::{EDOM, EINVAL, ENOSYS, EPERM, ERANGE};
use ffmpeg_next::format::{
    self,
    context::{Input, StreamIo},
    stream::Disposition,
};
use ffmpeg_next::{Stream, codec, frame, rescale};

use crate::frames::Frames;

/// Where a film is looked at for a picture that shows something, as parts of
/// its length: after the opening, and before what would spoil it.
const LOOKED_AT: [f64; 4] = [0.15, 0.22, 0.29, 0.36];
/// A picture shows something from this mean and this deviation of its
/// brightness, which goes up to 255.
const BRIGHT_ENOUGH: f64 = 40.0;
const VARIED_ENOUGH: f64 = 35.0;
/// How wide a picture is when its brightness is measured.
const MEASURED_WIDTH: u32 = 160;
/// The packets of a cover come before those of the film.
const PACKETS_BEFORE_COVER: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("FFmpeg: {0}")]
    Film(#[from] ffmpeg_next::Error),
    #[error("the picture is not written: {0}")]
    Encode(#[from] jpeg_encoder::EncodingError),
    #[error("the film is not given: {0}")]
    Input(#[from] io::Error),
    #[error("it has no cover")]
    NoCover,
    #[error("there is no picture there")]
    NoPicture,
    #[error("the picture is too large")]
    Size,
}

impl Error {
    /// Whether the film could not be read, where others are about what it holds.
    pub fn is_of_drive(&self) -> bool {
        match self {
            // FFmpeg says these of what is written in a film, or of what it asks for.
            Self::Film(ffmpeg_next::Error::Other { errno }) => {
                ![EDOM, EINVAL, ENOSYS, EPERM, ERANGE].contains(errno)
            }
            Self::Input(_) => true,
            _ => false,
        }
    }
}

pub struct Film {
    input: Input,
    /// Once one is asked for.
    frames: Option<Frames>,
}

impl Film {
    pub fn open() -> Result<Self, Error> {
        let film = StreamIo::from_read_seek(bathynomos_confined::standard_input()?)?;
        Ok(Self {
            input: format::input_from_stream(film, None, None)?,
            frames: None,
        })
    }

    pub fn about(&self) -> About {
        let title = self.input.metadata().get("title").map(str::to_owned);
        About {
            title,
            length: self.length(),
            has_cover: self.has_cover(),
        }
    }

    /// In seconds, when its file tells.
    fn length(&self) -> Option<f64> {
        #[expect(clippy::cast_precision_loss)]
        let length = self.input.duration() as f64 / f64::from(rescale::TIME_BASE.denominator());
        (length > 0.0).then_some(length)
    }

    /// Whether there is an upright cover, in a format that the views read.
    fn has_cover(&self) -> bool {
        self.cover_stream().is_some_and(|stream| {
            if ![codec::Id::MJPEG, codec::Id::PNG].contains(&stream.parameters().id()) {
                return false;
            }
            let decoder = codec::Context::from_parameters(stream.parameters())
                .and_then(|context| context.decoder().video());
            decoder.is_ok_and(|cover| cover.height() > cover.width())
        })
    }

    fn cover_stream(&self) -> Option<Stream<'_>> {
        let mut streams = self.input.streams();
        streams.find(|stream| stream.disposition().contains(Disposition::ATTACHED_PIC))
    }

    pub fn cover(&mut self) -> Result<Vec<u8>, Error> {
        let cover = self.cover_stream().ok_or(Error::NoCover)?.index();
        let mut packets = self.input.packets().take(PACKETS_BEFORE_COVER);
        let (_, packet) = packets
            .find(|(stream, _)| stream.index() == cover)
            .ok_or(Error::NoCover)?;
        Ok(packet.data().ok_or(Error::NoCover)?.to_owned())
    }

    /// The first picture that shows something, or the one that shows the most.
    pub fn telling(&mut self, width: u32) -> Result<frame::Video, Error> {
        let length = self.length().unwrap_or_default();
        let (frames, input) = self.frames()?;
        let mut best: Option<(f64, frame::Video)> = None;
        let mut missing = Error::NoPicture;
        for part in LOOKED_AT {
            let looked_at = frames.at(input, length * part).and_then(|frame| {
                // The same moment is chosen for every width.
                let small = frames.shown(&frame, MEASURED_WIDTH)?;
                Ok((brightness(&small), frame))
            });
            let ((mean, deviation), frame) = match looked_at {
                Ok(looked_at) => looked_at,
                Err(error) => {
                    missing = error;
                    continue;
                }
            };
            if mean >= BRIGHT_ENOUGH && deviation >= VARIED_ENOUGH {
                return frames.shown(&frame, width);
            }
            if best.as_ref().is_none_or(|(most, _)| deviation > *most) {
                best = Some((deviation, frame));
            }
        }
        let (_, frame) = best.ok_or(missing)?;
        frames.shown(&frame, width)
    }

    /// The picture shown at `position`, in seconds, in RGB. It is `width` wide, or as the
    /// film when it is not so wide.
    pub fn at(&mut self, position: f64, width: u32) -> Result<frame::Video, Error> {
        let (frames, input) = self.frames()?;
        let picture = frames.at(input, position)?;
        frames.shown(&picture, width)
    }

    fn frames(&mut self) -> Result<(&mut Frames, &mut Input), Error> {
        let frames = match self.frames.take() {
            Some(frames) => frames,
            None => Frames::of(&self.input)?,
        };
        Ok((self.frames.insert(frames), &mut self.input))
    }
}

/// The mean and the deviation of the brightness of a frame in RGB.
fn brightness(frame: &frame::Video) -> (f64, f64) {
    let row = frame.width() as usize * 3;
    let lines = frame.data(0).chunks(frame.stride(0));
    let (mut count, mut sum, mut squares) = (0.0, 0.0, 0.0);
    for pixel in lines
        .take(frame.height() as usize)
        .flat_map(|line| line[..row].as_chunks::<3>().0)
    {
        let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(f64::from);
        let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        count += 1.0;
        sum += light;
        squares += light * light;
    }
    let mean = sum / count;
    (mean, (squares / count - mean * mean).max(0.0).sqrt())
}
