//! Where the views see the pictures of a film, without a copy of them.

#![allow(unsafe_code)]

use bathynomos_player::surfaces::Picture;

#[cxx::bridge(namespace = "bathynomos::media")]
mod ffi {
    // SAFETY: declared with the header that defines them; what is shown gives its pixels
    // until it is dropped, which the screen does once no view has them.
    unsafe extern "C++" {
        include!("bathynomos-media-pages/film_screen.h");
        include!("cxx-qt-lib/qvariant.h");
        #[namespace = ""]
        type QVariant = cxx_qt_lib::QVariant;

        type FilmScreen;
        #[rust_name = "new_film_screen"]
        fn newFilmScreen() -> UniquePtr<FilmScreen>;
        fn show(self: Pin<&mut FilmScreen>, picture: Box<Shown>);
        fn clear(self: Pin<&mut FilmScreen>);
        fn object(self: Pin<&mut FilmScreen>) -> QVariant;
    }

    extern "Rust" {
        type Shown;
        fn width(self: &Shown) -> u32;
        fn height(self: &Shown) -> u32;
        /// From a line to the next, in bytes.
        fn stride(self: &Shown) -> usize;
        fn pixels(self: &Shown) -> *const u8;
    }
}

pub use ffi::{FilmScreen, new_film_screen};

/// A picture that a view may look at.
pub struct Shown(pub Picture);

impl Shown {
    fn width(&self) -> u32 {
        self.0.shape().width
    }

    fn height(&self) -> u32 {
        self.0.shape().height
    }

    fn stride(&self) -> usize {
        self.0.shape().stride()
    }

    fn pixels(&self) -> *const u8 {
        self.0.pixels()
    }
}
