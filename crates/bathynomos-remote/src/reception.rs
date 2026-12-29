//! Decodes what comes over a link, on the threads that bring it: it plays the sound, and keeps
//! the newest picture for the next refresh.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bathynomos_decoder::{Decoder, Error, Gpu, Library, Picture, sound};
use bathynomos_engine_io::audio::Audio;
use calloop::channel::Sender as Events;

use crate::plan;
use crate::source::{Codec, End, Receiver};

/// What the engine is told of a link.
pub enum News {
    /// [`Reception::take`] has one.
    Picture,
    Vibrate {
        controller: u8,
        low: u16,
        high: u16,
    },
    /// Whether the network carries what is sent.
    Quality(bool),
    /// What decodes will never do it for this link.
    NotDecoded,
    Ended(End),
}

/// Whole pictures in a row that fail before the decoder is given up. A whole one needs nothing
/// that the network may have lost.
const FAILURES: u8 = 3;

/// Counts the pictures that the decoder does not take.
#[derive(Default)]
struct Failures(u8);

impl Failures {
    /// Returns whether the decoder is to be given up.
    fn add(&mut self, whole: bool) -> bool {
        self.0 += u8::from(whole);
        self.0 >= FAILURES
    }
}

pub struct Decoding<'a> {
    pub library: &'a Arc<Library>,
    /// The GPU, for the codecs that it decodes at the size of the picture.
    pub gpu: Option<(Arc<Gpu>, Vec<Codec>)>,
    /// The library of the sound.
    pub sound: &'a Path,
    pub audio: &'a Arc<Mutex<Audio>>,
}

pub struct Reception<E> {
    link: u32,
    library: Arc<Library>,
    gpu: Option<(Arc<Gpu>, Vec<Codec>)>,
    pictures: Mutex<Option<(Decoder, Failures)>>,
    sound: Mutex<sound::Decoder>,
    audio: Arc<Mutex<Audio>>,
    newest: Mutex<Option<Picture>>,
    events: Events<E>,
}

impl<E: From<(u32, News)>> Reception<E> {
    /// Tells `events` what comes over the link that `link` names.
    pub fn new(
        link: u32,
        decoding: Decoding<'_>,
        events: Events<E>,
    ) -> bathynomos_decoder::Result<Self> {
        Ok(Self {
            link,
            library: Arc::clone(decoding.library),
            gpu: decoding.gpu,
            pictures: Mutex::new(None),
            sound: Mutex::new(sound::Decoder::load(decoding.sound)?),
            audio: Arc::clone(decoding.audio),
            newest: Mutex::new(None),
            events,
        })
    }

    /// The newest picture, once.
    pub fn take(&self) -> Option<Picture> {
        lock(&self.newest).take()
    }

    fn tell(&self, news: News) {
        // The engine is ending when it no longer listens.
        let _ = self.events.send((self.link, news).into());
    }
}

impl<E: From<(u32, News)> + Send> Receiver for Reception<E> {
    fn start(&self, codec: Codec, width: u16, height: u16) {
        let gpu = self
            .gpu
            .as_ref()
            .filter(|(_, codecs)| codecs.contains(&codec))
            .map(|(gpu, _)| gpu.as_ref());
        tracing::info!(?codec, width, height, on_gpu = gpu.is_some(), "the picture");
        match Decoder::new(&self.library, plan::decoder(codec), gpu) {
            Ok(decoder) => *lock(&self.pictures) = Some((decoder, Failures::default())),
            Err(error) => {
                tracing::error!(%error, "no decoder");
                self.tell(News::NotDecoded);
            }
        }
    }

    fn picture(&self, data: Vec<u8>, whole: bool) -> bool {
        let mut decoder = lock(&self.pictures);
        // Without one, no picture helps.
        let Some((decoding, failures)) = decoder.as_mut() else {
            return true;
        };
        match decoding.decode(&data) {
            Ok(picture) => {
                *failures = Failures::default();
                *lock(&self.newest) = Some(picture);
                self.tell(News::Picture);
                true
            }
            Err(error) if matches!(error, Error::NotOnGpu) || failures.add(whole) => {
                tracing::error!(%error, "no picture is decoded");
                *decoder = None;
                self.tell(News::NotDecoded);
                true
            }
            Err(error) => {
                tracing::debug!(%error, "asking for a whole picture");
                false
            }
        }
    }

    fn sound(&self, packet: Option<&[u8]>) {
        match lock(&self.sound).decode(packet) {
            Ok(samples) => lock(&self.audio).push(samples),
            Err(error) => tracing::debug!(%error, "a packet of sound is lost"),
        }
    }

    fn vibrate(&self, controller: u8, low: u16, high: u16) {
        self.tell(News::Vibrate {
            controller,
            low,
            high,
        });
    }

    fn quality(&self, good: bool) {
        self.tell(News::Quality(good));
    }

    fn end(&self, end: End) {
        self.tell(News::Ended(end));
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_pictures_tell_that_a_decoder_is_no_use() {
        let mut failures = Failures::default();
        for _ in 0..FAILURES * 2 {
            assert!(!failures.add(false));
        }
        for _ in 1..FAILURES {
            assert!(!failures.add(true));
        }
        assert!(failures.add(true));
    }
}
