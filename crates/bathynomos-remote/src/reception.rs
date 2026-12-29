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
    /// The GPU will never decode this link.
    NotOnGpu,
    Ended(End),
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
    pictures: Mutex<Option<Decoder>>,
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
            Ok(decoder) => *lock(&self.pictures) = Some(decoder),
            Err(error) => {
                tracing::error!(%error, "no decoder");
                if gpu.is_some() {
                    self.tell(News::NotOnGpu);
                }
            }
        }
    }

    fn picture(&self, data: Vec<u8>, _whole: bool) -> bool {
        let mut decoder = lock(&self.pictures);
        // Without one, no picture helps.
        let Some(decoding) = decoder.as_mut() else {
            return true;
        };
        match decoding.decode(&data) {
            Ok(picture) => {
                *lock(&self.newest) = Some(picture);
                self.tell(News::Picture);
                true
            }
            Err(Error::NotOnGpu) => {
                *decoder = None;
                self.tell(News::NotOnGpu);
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
