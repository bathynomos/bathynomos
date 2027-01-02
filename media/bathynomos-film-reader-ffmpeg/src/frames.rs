//! Pictures of a film, at any moment of it.

use ffmpeg_next::codec::{context::Context as CodecContext, decoder, discard::Discard};
use ffmpeg_next::format::{Pixel, context::Input};
use ffmpeg_next::software::scaling::{Context as Scaler, Flags};
use ffmpeg_next::{Packet, Rational, frame, media, rescale, rescale::Rescale};
use jpeg_encoder::{ColorType, Encoder};

use crate::film::Error;
use crate::{scaler, tone};

/// How far before a picture its keyframe is first looked for again, in
/// microseconds, when the film leads past it.
const FIRST_STEP_BACK: i64 = 1_000_000;
/// A picture is decoded before it is shown, and some formats seek by the time
/// of decoding: how far before the film's start its first can be, at most, in
/// microseconds.
const LONGEST_DECODING_LEAD: i64 = 10_000_000;
const JPEG_QUALITY: u8 = 85;

/// Takes pictures from a film.
pub struct Frames {
    stream: usize,
    time_base: Rational,
    /// The time its first picture or sound has in the file, in microseconds.
    start: i64,
    decoder: decoder::Video,
    scaler: Option<Scaler>,
}

impl Frames {
    pub fn of(film: &Input) -> Result<Self, Error> {
        let stream = film
            .streams()
            .best(media::Type::Video)
            .ok_or(ffmpeg_next::Error::StreamNotFound)?;
        let context = CodecContext::from_parameters(stream.parameters())?;
        let mut decoder = context.decoder();
        // Pictures that no other needs do not show in a small one.
        decoder.skip_frame(Discard::NonReference);
        Ok(Self {
            stream: stream.index(),
            time_base: stream.time_base(),
            start: start(film),
            decoder: decoder.video()?,
            scaler: None,
        })
    }

    /// The picture of `film` at `position`, as it writes it, for [`Self::shown`].
    pub fn at(&mut self, film: &mut Input, position: f64) -> Result<frame::Video, Error> {
        #[expect(clippy::cast_possible_truncation)]
        let microseconds = self.start.saturating_add((position * 1_000_000.0) as i64);
        let timestamp = microseconds.rescale(rescale::TIME_BASE, self.time_base);
        let keyframe = self.keyframe_before(film, microseconds)?;
        self.decode_until(film, keyframe, timestamp)
    }

    /// The last keyframe found at or before `wanted`, or the first of the film.
    /// Some formats, such as recordings of television, have no index: a seek
    /// there lands between two keyframes, and may miss the one before.
    fn keyframe_before(&self, film: &mut Input, wanted: i64) -> Result<Packet, Error> {
        let mut step_back = FIRST_STEP_BACK;
        let mut from = wanted;
        while from > self.start {
            film.seek(from, ..from.saturating_add(1))?;
            if let Some(keyframe) = self.next_keyframe(film, wanted) {
                return Ok(keyframe);
            }
            from = wanted - step_back;
            step_back *= 2;
        }
        film.seek(
            self.start - LONGEST_DECODING_LEAD,
            ..self.start.saturating_add(1),
        )?;
        self.next_keyframe(film, i64::MAX).ok_or(Error::NoPicture)
    }

    /// The next keyframe, unless the film reaches `end` before.
    fn next_keyframe(&self, film: &mut Input, end: i64) -> Option<Packet> {
        let (video, time_base) = (self.stream, self.time_base);
        film.packets()
            .filter(|(stream, _)| stream.index() == video)
            .map(|(_, packet)| packet)
            .take_while(|packet| {
                packet
                    .pts()
                    .or(packet.dts())
                    .is_none_or(|at| at.rescale(time_base, rescale::TIME_BASE) <= end)
            })
            .find(Packet::is_key)
    }

    /// The first picture at or after `timestamp`, or the last of the film,
    /// decoded from a keyframe and what follows it.
    fn decode_until(
        &mut self,
        film: &mut Input,
        keyframe: Packet,
        timestamp: i64,
    ) -> Result<frame::Video, Error> {
        self.decoder.flush();
        let mut picture = frame::Video::empty();
        let mut last = None;
        let video = self.stream;
        let following = film
            .packets()
            .filter(|(stream, _)| stream.index() == video)
            .map(|(_, packet)| packet);
        for packet in std::iter::once(keyframe).chain(following) {
            // A damaged packet costs its pictures, not those that follow.
            if self.decoder.send_packet(&packet).is_err() {
                continue;
            }
            while self.decoder.receive_frame(&mut picture).is_ok() {
                if picture.timestamp().is_some_and(|at| at >= timestamp) {
                    return Ok(picture);
                }
                last = Some(std::mem::replace(&mut picture, frame::Video::empty()));
            }
        }
        self.decoder.send_eof()?;
        while self.decoder.receive_frame(&mut picture).is_ok() {
            if picture.timestamp().is_some_and(|at| at >= timestamp) {
                return Ok(picture);
            }
            last = Some(std::mem::replace(&mut picture, frame::Video::empty()));
        }
        last.ok_or(Error::NoPicture)
    }

    /// A picture of the film in RGB, at most `width` wide.
    pub fn shown(&mut self, picture: &frame::Video, width: u32) -> Result<frame::Video, Error> {
        let (format, from) = (picture.format(), (picture.width(), picture.height()));
        let to = fitting(from, picture.aspect_ratio(), width);
        let light = scaler::light(picture);
        let written = match light {
            Some(_) => Pixel::RGB48LE,
            None => Pixel::RGB24,
        };
        let known = self.scaler.take().filter(|scaler| {
            let (input, output) = (scaler.input(), scaler.output());
            let from_same = (input.format, input.width, input.height) == (format, from.0, from.1);
            from_same && (output.format, output.width, output.height) == (written, to.0, to.1)
        });
        let scaler = match known {
            Some(scaler) => scaler,
            None => Scaler::get(format, from.0, from.1, written, to.0, to.1, Flags::AREA)?,
        };
        let scaler = self.scaler.insert(scaler);
        scaler::tell_colors(scaler, picture);
        let mut scaled = frame::Video::empty();
        scaler.run(picture, &mut scaled)?;
        Ok(match light {
            Some(light) => tone::to_standard(&scaled, light),
            None => scaled,
        })
    }
}

fn start(input: &Input) -> i64 {
    input
        .streams()
        .filter(|stream| {
            matches!(
                stream.parameters().medium(),
                media::Type::Video | media::Type::Audio
            )
        })
        .filter(|stream| stream.start_time() != ffmpeg_next::ffi::AV_NOPTS_VALUE)
        .map(|stream| {
            stream
                .start_time()
                .rescale(stream.time_base(), rescale::TIME_BASE)
        })
        .min()
        .unwrap_or_default()
}

/// The size, at most `widest` wide, that keeps the proportions of a picture
/// whose pixels are `pixel` wide for their height; zero stands for square ones.
fn fitting((width, height): (u32, u32), pixel: Rational, widest: u32) -> (u32, u32) {
    let pixel = if pixel.numerator() > 0 {
        f64::from(pixel)
    } else {
        1.0
    };
    let shown = f64::from(width) * pixel;
    let scale = (f64::from(widest) / shown).min(1.0);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let round = |side: f64| (side.round() as u32).max(1);
    (round(shown * scale), round(f64::from(height) * scale))
}

/// The JPEG file of a picture in RGB.
pub fn jpeg(picture: &frame::Video) -> Result<Vec<u8>, Error> {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let row = width * 3;
    let pixels: Vec<u8> = picture
        .data(0)
        .chunks(picture.stride(0))
        .take(height)
        .flat_map(|line| &line[..row])
        .copied()
        .collect();
    let (width, height) = (
        u16::try_from(width).map_err(|_| Error::Size)?,
        u16::try_from(height).map_err(|_| Error::Size)?,
    );
    let mut jpeg = Vec::new();
    Encoder::new(&mut jpeg, JPEG_QUALITY).encode(&pixels, width, height, ColorType::Rgb)?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_the_proportions_of_the_film() {
        let square = Rational(1, 1);
        assert_eq!(fitting((1920, 1080), square, 320), (320, 180));
        assert_eq!(fitting((1920, 800), Rational(0, 1), 320), (320, 133));
        assert_eq!(fitting((720, 576), Rational(64, 45), 320), (320, 180));
    }

    #[test]
    fn a_picture_is_never_wider_than_the_film() {
        assert_eq!(fitting((640, 360), Rational(1, 1), 1920), (640, 360));
        assert_eq!(fitting((720, 576), Rational(64, 45), 1920), (1024, 576));
    }
}
