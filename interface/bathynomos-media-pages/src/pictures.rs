//! The covers that the pages ask for, read on threads of their own.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use bathynomos_kit::readers::{Count, Read, Readers};
use bathynomos_media::source::Source;
use bathynomos_media::title::Id;
use cxx::UniquePtr;
use cxx_qt_lib::{QQmlEngine, QString};

const PROVIDER: &str = "media";
/// Of the covers that were shown, so that scrolling back reads none again.
const MEMORY: usize = 64 << 20;
const READERS: Count = Count {
    threads: 3,
    others: 3,
    ahead: 0,
};

#[cxx::bridge(namespace = "bathynomos::media")]
mod ffi {
    // SAFETY: declared with the header that defines them; the engine owns what
    // `provideCovers` gives it.
    unsafe extern "C++" {
        include!("bathynomos-media-pages/pictures.h");
        #[namespace = ""]
        type QQmlEngine = cxx_qt_lib::QQmlEngine;
        #[namespace = ""]
        type QString = cxx_qt_lib::QString;

        #[rust_name = "provide_covers"]
        fn provideCovers(
            engine: Pin<&mut QQmlEngine>,
            name: &QString,
            memory: usize,
            covers: Box<Covers>,
        );

        type Reply;
        fn wanted(self: &Reply) -> bool;
        fn finish(self: Pin<&mut Reply>, file: &[u8]);
    }

    extern "Rust" {
        type Covers;
        /// Called from any thread.
        fn read(self: &Covers, address: &str, reply: UniquePtr<Reply>);
    }
}

// SAFETY: it only holds a QPromise, which any one thread may fulfil, and a size.
unsafe impl Send for ffi::Reply {}

/// The titles by the numbers that stand for them in the addresses of their covers.
#[derive(Debug, Default)]
pub struct Addresses {
    titles: Vec<Id>,
    places: HashMap<Id, usize>,
}

impl Addresses {
    pub fn of(&mut self, id: &Id) -> String {
        let place = *self.places.entry(id.clone()).or_insert_with(|| {
            self.titles.push(id.clone());
            self.titles.len() - 1
        });
        format!("image://{PROVIDER}/{place}")
    }

    fn title(&self, address: &str) -> Option<&Id> {
        self.titles.get(address.parse::<usize>().ok()?)
    }
}

struct Asked {
    id: Id,
    reply: UniquePtr<ffi::Reply>,
}

struct OfSource(Arc<dyn Source>);

impl Read for OfSource {
    type Asked = Asked;
    type Ahead = ();

    fn is_first(_: &Asked) -> bool {
        false
    }

    fn is_wanted(asked: &Asked) -> bool {
        asked.reply.as_ref().is_some_and(ffi::Reply::wanted)
    }

    fn answer(&self, mut asked: Asked) {
        // A reply that is dropped is one without a picture.
        if let (Some(file), Some(reply)) = (self.0.cover(&asked.id), asked.reply.as_mut()) {
            reply.finish(&file);
        }
    }

    fn prepare(&self, (): ()) {}
}

struct Covers {
    addresses: Arc<Mutex<Addresses>>,
    readers: Readers<OfSource>,
}

impl Covers {
    fn read(&self, address: &str, reply: UniquePtr<ffi::Reply>) {
        let addresses = self.addresses.lock();
        let addresses = addresses.unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = addresses.title(address).cloned() {
            self.readers.ask(Asked { id, reply });
        }
    }
}

/// Has the views of this engine find the covers of `source` at these addresses.
pub fn provide(
    engine: Pin<&mut QQmlEngine>,
    source: Arc<dyn Source>,
    addresses: Arc<Mutex<Addresses>>,
) -> io::Result<()> {
    let readers = Readers::open(OfSource(source), READERS)?;
    let covers = Box::new(Covers { addresses, readers });
    ffi::provide_covers(engine, &QString::from(PROVIDER), MEMORY, covers);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_stands_for_one_title() {
        let mut addresses = Addresses::default();
        let [film, album] = [Id::Film("1".to_owned()), Id::Album("1".to_owned())];
        let of_film = addresses.of(&film);
        assert_ne!(addresses.of(&album), of_film);
        assert_eq!(addresses.of(&film), of_film);
        let number = of_film.rsplit('/').next().unwrap_or_default();
        assert_eq!(addresses.title(number), Some(&film));
        assert_eq!(addresses.title("9"), None);
        assert_eq!(addresses.title("film"), None);
    }
}
