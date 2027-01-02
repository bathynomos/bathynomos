//! Has libmpv read the files that the program was given, which it cannot open itself.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::slice;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bathynomos_player::given::Given;
use libmpv2::{Mpv, mpv_error};
use libmpv2_sys as sys;

const SCHEME: &CStr = c"given";

/// Those that libmpv may open, by their numbers.
#[derive(Default)]
pub struct Files {
    all: Mutex<HashMap<u64, Given>>,
    next: AtomicU64,
}

impl Files {
    /// They last as long as the program, as libmpv can read them until it ends.
    pub fn of(mpv: &Mpv) -> Result<&'static Self, libmpv2::Error> {
        let files: &'static Self = Box::leak(Box::default());
        // SAFETY: the client is valid, and the files are never freed.
        let added = unsafe {
            let user_data = std::ptr::from_ref(files).cast_mut().cast();
            sys::mpv_stream_cb_add_ro(mpv.ctx.as_ptr(), SCHEME.as_ptr(), user_data, Some(open))
        };
        if added < 0 {
            return Err(libmpv2::Error::Raw(added));
        }
        Ok(files)
    }

    /// The address where libmpv finds this file, once, and whether it is fetched from afar,
    /// which libmpv does not know.
    pub fn put(&self, file: File) -> io::Result<(String, bool)> {
        let given = Given::new(file)?;
        let is_fetched = given.is_fetched();
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        self.lock().insert(number, given);
        Ok((
            format!("{}://{number}", SCHEME.to_string_lossy()),
            is_fetched,
        ))
    }

    /// The one at this address will not be opened, unless it is already.
    pub fn forget(&self, address: &str) {
        self.take(address);
    }

    /// Those that are not open yet will not be.
    pub fn clear(&self) {
        self.lock().clear();
    }

    fn take(&self, address: &str) -> Option<Given> {
        let (_, number) = address.split_once("://")?;
        self.lock().remove(&number.parse().ok()?)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Given>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

unsafe extern "C" fn open(
    files: *mut c_void,
    address: *mut c_char,
    into: *mut sys::mpv_stream_cb_info,
) -> c_int {
    // SAFETY: libmpv gives back what it was given with the scheme, and the address that it
    // opens.
    let (files, address) = unsafe { (&*files.cast::<Files>(), CStr::from_ptr(address)) };
    let Some(file) = files.take(&address.to_string_lossy()) else {
        return mpv_error::LoadingFailed;
    };
    // SAFETY: libmpv has it filled here.
    let into = unsafe { &mut *into };
    into.cookie = Box::into_raw(Box::new(file)).cast();
    into.read_fn = Some(read);
    into.seek_fn = Some(seek);
    into.size_fn = Some(size);
    into.close_fn = Some(close);
    into.cancel_fn = Some(cancel);
    0
}

/// # Safety
///
/// It is the cookie of a file that is not closed yet.
unsafe fn opened<'a>(cookie: *mut c_void) -> &'a Given {
    // SAFETY: as the caller promises.
    unsafe { &*cookie.cast() }
}

unsafe extern "C" fn read(cookie: *mut c_void, into: *mut c_char, count: u64) -> i64 {
    // SAFETY: libmpv only reads what is open.
    let given = unsafe { opened(cookie) };
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    // SAFETY: libmpv gives this much room, which holds bytes already.
    let into = unsafe { slice::from_raw_parts_mut(into.cast::<u8>(), count) };
    loop {
        match given.read(into) {
            Ok(count) => return count as i64,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return -1,
        }
    }
}

unsafe extern "C" fn seek(cookie: *mut c_void, place: i64) -> i64 {
    // SAFETY: as in `read`.
    let given = unsafe { opened(cookie) };
    let to = u64::try_from(place).ok();
    match to.map(|to| given.go_to(to)) {
        Some(Ok(())) => place,
        _ => mpv_error::Generic.into(),
    }
}

unsafe extern "C" fn size(cookie: *mut c_void) -> i64 {
    // SAFETY: as in `read`.
    let size = unsafe { opened(cookie) }.size().ok();
    let size = size.and_then(|it| i64::try_from(it).ok());
    size.unwrap_or(mpv_error::Unsupported.into())
}

unsafe extern "C" fn close(cookie: *mut c_void) {
    // SAFETY: it was a box, which libmpv closes once, after all the rest.
    drop(unsafe { Box::from_raw(cookie.cast::<Given>()) });
}

/// Another thread may be reading.
unsafe extern "C" fn cancel(cookie: *mut c_void) {
    // SAFETY: libmpv only cancels what is open.
    unsafe { opened(cookie) }.give_up();
}
