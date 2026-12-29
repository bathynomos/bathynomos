//! The sound: Opus, by BathynomOS's build of libopus.

use std::ffi::{CStr, c_char, c_int};
use std::path::Path;
use std::ptr::{self, NonNull};

use crate::library::functions;
use crate::{Error, Result};

/// Where the image has the library.
pub const PATH: &str = "/usr/lib/bathynomos/libopus.so";

/// Samples in a second, for each channel.
pub const RATE: u32 = 48_000;
/// Left, then right.
pub const CHANNELS: usize = 2;

/// Samples of each channel in the longest packet, of 120 ms.
const LONGEST: usize = RATE as usize * 120 / 1000;
/// Those of the packets of a game, of 5 ms.
const SHORT: usize = RATE as usize * 5 / 1000;

/// `OpusDecoder`, which the library alone reads and writes.
pub enum Context {}

// The declarations are those of its headers, at the commit of `libraries/libopus/recipe.toml`.
functions!(Opus {
    new_decoder = c"opus_decoder_create": fn(i32, c_int, *mut c_int) -> *mut Context,
    free_decoder = c"opus_decoder_destroy": fn(*mut Context),
    decode = c"opus_decode": fn(*mut Context, *const u8, i32, *mut i16, c_int, c_int) -> c_int,
    describe = c"opus_strerror": fn(c_int) -> *const c_char,
});

/// Decodes one stream of sound, in stereo.
pub struct Decoder {
    library: Opus,
    context: NonNull<Context>,
    /// Samples of each channel in the last packet, which one that is lost had too.
    last: usize,
    samples: Vec<i16>,
}

// SAFETY: the context belongs to this value alone, and the library has no thread in mind.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn load(path: &Path) -> Result<Self> {
        // SAFETY: the library is BathynomOS's own build, with nothing to run when it is loaded, and
        // the declarations are those of its headers.
        let library = unsafe { Opus::find(libloading::Library::new(path)?)? };
        let mut status = 0;
        // SAFETY: the rate and the count of channels are ones that the library takes.
        let context = unsafe {
            (library.new_decoder)(RATE.cast_signed(), CHANNELS as c_int, &raw mut status)
        };
        let context = NonNull::new(context).ok_or(Error::Memory)?;
        Ok(Self {
            library,
            context,
            last: SHORT,
            samples: vec![0; LONGEST * CHANNELS],
        })
    }

    /// The sound of the next packet, its channels side by side. For one that was lost, `None`,
    /// or that makes no sense, it is what most likely follows the ones before.
    pub fn decode(&mut self, packet: Option<&[u8]>) -> Result<&[i16]> {
        let decoded = packet.map(|packet| self.run(packet, LONGEST));
        let count = match decoded {
            Some(Ok(count)) => count,
            _ => self.run(&[], self.last)?,
        };
        self.last = count;
        Ok(&self.samples[..count * CHANNELS])
    }

    /// Decodes `packet`, or makes up `most` samples of each channel for an empty one.
    fn run(&mut self, packet: &[u8], most: usize) -> Result<usize> {
        let length = i32::try_from(packet.len()).map_err(|_| Error::Memory)?;
        let data = if packet.is_empty() {
            ptr::null()
        } else {
            packet.as_ptr()
        };
        // SAFETY: the packet is as long as it says, and `samples` has room for the longest.
        let count = unsafe {
            (self.library.decode)(
                self.context.as_ptr(),
                data,
                length,
                self.samples.as_mut_ptr(),
                most as c_int,
                0,
            )
        };
        usize::try_from(count).map_err(|_| {
            // SAFETY: the library gives a constant text for every code.
            let words = unsafe { CStr::from_ptr((self.library.describe)(count)) };
            Error::Failed(words.to_string_lossy().into_owned())
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the context is this value's, and is freed once.
        unsafe { (self.library.free_decoder)(self.context.as_ptr()) };
    }
}
