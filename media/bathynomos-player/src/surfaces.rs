//! The memory where a program draws the pictures of a film, and the application finds them.

#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::ptr::{self, NonNull};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, fcntl_get_seals, fstat, ftruncate};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use serde::{Deserialize, Serialize};

use crate::film::Order;
use crate::wire::Wire;

/// One is shown, one is ready, and one is drawn.
pub const COUNT: usize = 3;
/// Of a pixel: red, green, blue, and one that means nothing.
const PIXEL: u32 = 4;
/// What libmpv wants lines to be a multiple of, in bytes.
const ALIGNMENT: u32 = 64;
/// More than any screen has, on a side.
const LARGEST: u32 = 8192;

/// How the pictures are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    /// Counts the surfaces that were made.
    pub number: u64,
    pub width: u32,
    pub height: u32,
}

impl Shape {
    /// Of a line, in bytes.
    pub fn stride(&self) -> usize {
        (self.width * PIXEL).next_multiple_of(ALIGNMENT) as usize
    }

    fn length(&self) -> usize {
        self.stride() * self.height as usize
    }

    fn check(&self) -> io::Result<()> {
        if [self.width, self.height]
            .iter()
            .all(|side| (1..=LARGEST).contains(side))
        {
            Ok(())
        } else {
            Err(io::Error::other("no picture has this size"))
        }
    }
}

/// Memory that two processes see.
pub struct Surface {
    start: NonNull<u8>,
    length: usize,
}

// SAFETY: it is only an address, and the memory there belongs to no thread.
unsafe impl Send for Surface {}
// SAFETY: as above; who writes there, or reads, is told by messages.
unsafe impl Sync for Surface {}

impl Surface {
    /// One to draw on, and what gives it to another process.
    pub fn new(shape: &Shape) -> io::Result<(Self, OwnedFd)> {
        shape.check()?;
        let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
        let file = rustix::fs::memfd_create("film", flags)?;
        ftruncate(&file, shape.length() as u64)?;
        fcntl_add_seals(&file, SealFlags::SHRINK | SealFlags::GROW | SealFlags::SEAL)?;
        let writes = ProtFlags::READ | ProtFlags::WRITE;
        Ok((Self::map(&file, shape.length(), writes)?, file))
    }

    /// One that another process draws on.
    fn given(file: &File, shape: &Shape) -> io::Result<Self> {
        // Memory that is taken away while it is read would end this process.
        if !fcntl_get_seals(file)?.contains(SealFlags::SHRINK) {
            return Err(io::Error::other("the pictures could be taken away"));
        }
        if usize::try_from(fstat(file)?.st_size) != Ok(shape.length()) {
            return Err(io::Error::other("the pictures have another size"));
        }
        Self::map(file, shape.length(), ProtFlags::READ)
    }

    fn map(file: impl AsFd, length: usize, access: ProtFlags) -> io::Result<Self> {
        // SAFETY: the system chooses the place, where nothing else is.
        let start = unsafe { mmap(ptr::null_mut(), length, access, MapFlags::SHARED, file, 0) }?;
        let start = NonNull::new(start.cast()).ok_or(io::ErrorKind::OutOfMemory)?;
        Ok(Self { start, length })
    }

    /// Its first pixel. Another process may change them at any time.
    pub fn pixels(&self) -> *mut u8 {
        self.start.as_ptr()
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: it was mapped so, and nothing looks at it any more. It cannot fail then.
        let _ = unsafe { munmap(self.pixels().cast(), self.length) };
    }
}

/// A picture of the film. The program draws on it again once this is dropped.
pub struct Picture {
    surface: Arc<Surface>,
    shape: Shape,
    place: usize,
    wire: Weak<Wire>,
}

impl Picture {
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// Its first pixel, for as long as this lasts. A program that is faulty may change it
    /// meanwhile.
    pub fn pixels(&self) -> *const u8 {
        self.surface.pixels()
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let free = Order::Free {
            surfaces: self.shape.number,
            place: self.place,
        };
        // A program that is gone draws nothing more.
        if let Some(wire) = self.wire.upgrade() {
            let _ = wire.send(&free, &[] as &[File]);
        }
    }
}

/// The surfaces that the application was last given.
#[derive(Default)]
pub(crate) struct Screen(Mutex<State>);

#[derive(Default)]
struct State {
    surfaces: Vec<Arc<Surface>>,
    shape: Option<Shape>,
    wire: Weak<Wire>,
}

impl Screen {
    /// Tells there that a picture is free.
    pub fn answer(&self, wire: &Arc<Wire>) {
        self.state().wire = Arc::downgrade(wire);
    }

    pub fn take(&self, shape: Shape, files: Vec<File>) -> io::Result<()> {
        shape.check()?;
        let surfaces = files.iter().map(|file| Surface::given(file, &shape));
        let surfaces = surfaces
            .map(|it| it.map(Arc::new))
            .collect::<io::Result<_>>()?;
        let mut state = self.state();
        (state.surfaces, state.shape) = (surfaces, Some(shape));
        Ok(())
    }

    pub fn picture(&self, place: usize) -> Option<Picture> {
        let state = self.state();
        Some(Picture {
            surface: Arc::clone(state.surfaces.get(place)?),
            shape: state.shape?,
            place,
            wire: Weak::clone(&state.wire),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: Shape = Shape {
        number: 1,
        width: 20,
        height: 2,
    };

    #[test]
    fn a_picture_is_seen_then_given_back() -> io::Result<()> {
        let (application, program) = Wire::pair()?;
        let application = Arc::new(application);
        let (surface, file) = Surface::new(&SHAPE)?;
        assert_eq!(surface.length, 2 * 128);
        // SAFETY: it is within the surface.
        unsafe { surface.pixels().write(7) };
        let screen = Screen::default();
        screen.answer(&application);
        screen.take(SHAPE, vec![file.into()])?;
        assert!(screen.picture(1).is_none());
        let picture = screen.picture(0).ok_or(io::ErrorKind::NotFound)?;
        // SAFETY: as above.
        assert_eq!(unsafe { picture.pixels().read() }, 7);
        // It outlives the surfaces that replace it.
        screen.take(SHAPE, Vec::new())?;
        assert_eq!(picture.shape(), &SHAPE);
        drop(picture);
        let freed = program.receive()?.map(|(order, _)| order);
        let free = Order::Free {
            surfaces: 1,
            place: 0,
        };
        assert_eq!(freed, Some(free));
        Ok(())
    }

    #[test]
    fn memory_that_could_be_taken_away_is_refused() -> io::Result<()> {
        let screen = Screen::default();
        let loose = rustix::fs::memfd_create("film", MemfdFlags::CLOEXEC)?;
        ftruncate(&loose, SHAPE.length() as u64)?;
        assert!(screen.take(SHAPE, vec![loose.into()]).is_err());
        let (_, short) = Surface::new(&SHAPE)?;
        let taller = Shape { height: 3, ..SHAPE };
        assert!(screen.take(taller, vec![short.into()]).is_err());
        let huge = Shape {
            width: u32::MAX,
            ..SHAPE
        };
        assert!(screen.take(huge, Vec::new()).is_err());
        Ok(())
    }
}
