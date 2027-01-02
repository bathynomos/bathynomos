//! Where the views see the pictures of a film.

#![allow(unsafe_code)]

use std::os::fd::AsRawFd as _;
use std::ptr;

use bathynomos_player::surfaces::{Buffer, Picture, Pixels, XRGB8888};

#[cxx::bridge(namespace = "bathynomos::media")]
mod ffi {
    /// A part of a picture that is in the memory of the chip.
    struct Plane {
        /// Open for as long as the picture is there.
        file: i32,
        offset: u32,
        pitch: u32,
    }

    // SAFETY: declared with the header that defines them; what is shown gives its pixels
    // until it is dropped, which the screen does once no view has them.
    unsafe extern "C++" {
        include!("bathynomos-media-pages/film_screen.h");
        include!("cxx-qt-lib/qvariant.h");
        #[namespace = ""]
        type QVariant = cxx_qt_lib::QVariant;

        type FilmScreen;
        #[rust_name = "new_film_screen"]
        fn newFilmScreen(listener: Box<Listener>) -> UniquePtr<FilmScreen>;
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
        /// Nothing tells its stride nor its pixels then, but what follows.
        fn is_on_chip(self: &Shown) -> bool;
        /// That of all those on the chip, in the words of Linux.
        fn format(self: &Shown) -> u32;
        fn has_modifier(self: &Shown) -> bool;
        fn modifier(self: &Shown) -> u64;
        fn planes(self: &Shown) -> Vec<Plane>;

        type Listener;
        /// The chip with this render node draws the views, and takes the pictures that it
        /// has in its memory. With an empty one, none does. Called from any thread.
        fn draws_on(self: &Listener, chip: &str);
    }
}

pub use ffi::{FilmScreen, new_film_screen};

/// Is told of the chip that draws the views.
pub struct Listener(pub Box<dyn Fn(Option<String>) + Send + Sync>);

impl Listener {
    fn draws_on(&self, chip: &str) {
        (self.0)(Some(chip.to_owned()).filter(|chip| !chip.is_empty()));
    }
}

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
        match self.0.pixels() {
            Pixels::Memory(pixels) => pixels,
            Pixels::Chip(_) => ptr::null(),
        }
    }

    fn buffer(&self) -> Option<&Buffer> {
        match self.0.pixels() {
            Pixels::Memory(_) => None,
            Pixels::Chip(buffer) => Some(buffer),
        }
    }

    fn is_on_chip(&self) -> bool {
        self.buffer().is_some()
    }

    #[expect(clippy::unused_self, reason = "C++ asks a picture for it")]
    fn format(&self) -> u32 {
        XRGB8888
    }

    fn has_modifier(&self) -> bool {
        self.buffer().is_some_and(|it| it.layout.modifier.is_some())
    }

    fn modifier(&self) -> u64 {
        self.buffer()
            .and_then(|buffer| buffer.layout.modifier)
            .unwrap_or_default()
    }

    fn planes(&self) -> Vec<ffi::Plane> {
        let parts = self.buffer().into_iter();
        let parts = parts.flat_map(|buffer| buffer.files.iter().zip(&buffer.layout.planes));
        parts
            .map(|(file, plane)| ffi::Plane {
                file: file.as_raw_fd(),
                offset: plane.offset,
                pitch: plane.pitch,
            })
            .collect()
    }
}
