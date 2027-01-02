//! The memory where a program draws the pictures of a film, and the application finds them.

#![allow(unsafe_code)]

use std::ffi::c_int;
use std::fs::File;
use std::io::{self, Seek as _, SeekFrom};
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
/// And the chip may still read one that is not shown any more.
pub const COUNT_ON_CHIP: usize = 4;
/// The most parts that a picture has in the memory of a chip.
const MOST_PLANES: usize = 4;
/// Of a pixel: red, green, blue, and one that is always 255.
const PIXEL: u32 = 4;
/// What libmpv wants lines to be a multiple of, in bytes.
const ALIGNMENT: u32 = 64;
/// `DRM_FORMAT_XRGB8888`: as [`PIXEL`], with blue first.
pub const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
/// `DRM_FORMAT_MOD_LINEAR`: line after line.
const LINEAR: u64 = 0;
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
    /// Its width and its height, for what wants them so.
    pub fn sides(&self) -> [c_int; 2] {
        [self.width, self.height].map(|side| c_int::try_from(side).unwrap_or(c_int::MAX))
    }

    /// In memory: of a line, in bytes.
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

/// How a chip keeps a picture, in the words of Linux. Its pixels are [`XRGB8888`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    /// Its `DRM_FORMAT_MOD`, where the driver tells it.
    pub modifier: Option<u64>,
    pub planes: Vec<Plane>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plane {
    /// In bytes, from the start of its file.
    pub offset: u32,
    /// From a line to the next, in bytes.
    pub pitch: u32,
}

/// Memory of a chip, which draws there for one process and reads for another.
pub struct Buffer {
    pub layout: Layout,
    /// A `dma-buf` for each plane.
    pub files: Vec<File>,
}

/// Where the pixels of a picture are.
pub enum Pixels<'a> {
    /// The first of them. A program that is faulty may change them at any time.
    Memory(*const u8),
    Chip(&'a Buffer),
}

enum Place {
    Memory(Surface),
    Chip(Buffer),
}

/// Whether the lines of a picture are all in this memory. Only the driver knows, where it has
/// an order of its own.
fn holds(mut file: &File, plane: &Plane, shape: &Shape) -> bool {
    let end = u64::from(plane.offset) + u64::from(plane.pitch) * u64::from(shape.height);
    plane.pitch >= shape.width * PIXEL && file.seek(SeekFrom::End(0)).is_ok_and(|size| end <= size)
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
    surface: Arc<Place>,
    shape: Shape,
    place: usize,
    wire: Weak<Wire>,
}

impl Picture {
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// They are there for as long as this lasts.
    pub fn pixels(&self) -> Pixels<'_> {
        match &*self.surface {
            Place::Memory(surface) => Pixels::Memory(surface.pixels()),
            Place::Chip(buffer) => Pixels::Chip(buffer),
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let free = Order::Free {
            surfaces: self.shape.number,
            place: self.place,
        };
        // A program that is gone draws nothing more, nor does one that reads nothing.
        if let Some(wire) = self.wire.upgrade()
            && wire.send(&free, &[] as &[File]).is_err()
        {
            let _ = wire.close();
        }
    }
}

/// The surfaces that the application was last given.
#[derive(Default)]
pub(crate) struct Screen(Mutex<State>);

#[derive(Default)]
struct State {
    surfaces: Vec<Arc<Place>>,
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
        let surfaces = surfaces.map(|it| it.map(Place::Memory));
        self.replace(shape, surfaces.collect::<io::Result<_>>()?);
        Ok(())
    }

    /// The files of each are after those of the one before.
    pub fn take_buffers(
        &self,
        shape: Shape,
        layouts: Vec<Layout>,
        files: Vec<File>,
    ) -> io::Result<()> {
        shape.check()?;
        let mut files = files.into_iter();
        let mut buffers = Vec::new();
        for layout in layouts {
            let count = layout.planes.len();
            let files: Vec<_> = files.by_ref().take(count).collect();
            if !(1..=MOST_PLANES).contains(&count) || files.len() != count {
                return Err(io::Error::other("the pictures have other parts"));
            }
            if layout.modifier.is_none_or(|it| it == LINEAR) {
                let holds = |(file, plane)| holds(file, plane, &shape);
                if !files.iter().zip(&layout.planes).all(holds) {
                    return Err(io::Error::other(
                        "the pictures are larger than their memory",
                    ));
                }
            }
            buffers.push(Place::Chip(Buffer { layout, files }));
        }
        self.replace(shape, buffers);
        Ok(())
    }

    fn replace(&self, shape: Shape, surfaces: Vec<Place>) {
        let mut state = self.state();
        state.surfaces = surfaces.into_iter().map(Arc::new).collect();
        state.shape = Some(shape);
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
        let Pixels::Memory(pixels) = picture.pixels() else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        // SAFETY: as above.
        assert_eq!(unsafe { pixels.read() }, 7);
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

    #[test]
    fn a_buffer_has_a_file_for_each_part() -> io::Result<()> {
        let screen = Screen::default();
        let plane = Plane {
            offset: 0,
            pitch: 128,
        };
        let layout = |count| Layout {
            modifier: None,
            planes: vec![plane; count],
        };
        let files = |count: usize| -> io::Result<Vec<File>> {
            let file = |_| Ok(Surface::new(&SHAPE)?.1.into());
            (0..count).map(file).collect()
        };
        for (parts, count) in [(vec![1, 2], 2), (vec![0], 0), (vec![5], 5)] {
            let layouts = parts.into_iter().map(layout).collect();
            assert!(screen.take_buffers(SHAPE, layouts, files(count)?).is_err());
        }
        screen.take_buffers(SHAPE, vec![layout(1), layout(2)], files(3)?)?;
        let picture = screen.picture(1).ok_or(io::ErrorKind::NotFound)?;
        let Pixels::Chip(buffer) = picture.pixels() else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        assert_eq!(buffer.files.len(), 2);
        for wrong in [Plane { offset: 1, ..plane }, Plane { pitch: 64, ..plane }] {
            let mut layout = layout(1);
            layout.planes = vec![wrong];
            assert!(screen.take_buffers(SHAPE, vec![layout], files(1)?).is_err());
        }
        Ok(())
    }
}
