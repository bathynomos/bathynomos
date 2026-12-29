//! The evaluation of the achievements of a game, after each of its frames.

#![allow(unsafe_code)]

use std::alloc::{Layout, handle_alloc_error};
use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};

/// `RC_RUNTIME_EVENT_ACHIEVEMENT_TRIGGERED`
const TRIGGERED: u8 = 3;
/// `RC_RUNTIME_EVENT_ACHIEVEMENT_DISABLED`
const DISABLED: u8 = 9;

#[repr(C)]
struct RawRuntime {
    _opaque: [u8; 0],
    _not_send: PhantomData<*mut u8>,
}

#[repr(C)]
struct Event {
    id: u32,
    value: i32,
    kind: u8,
}

/// `rc_trigger_t`
#[repr(C)]
struct Trigger {
    requirement: *mut c_void,
    alternative: *mut c_void,
    measured_value: u32,
    measured_target: u32,
    state: u8,
    has_hits: u8,
    measured_as_percent: u8,
    has_memrefs: u8,
}

type OnEvent = extern "C" fn(*const Event);
type HasAddress = extern "C" fn(address: u32) -> c_int;
type Peek = extern "C" fn(address: u32, bytes: u32, reader: *mut c_void) -> u32;

unsafe extern "C" {
    fn rc_runtime_alloc() -> *mut RawRuntime;
    fn rc_runtime_destroy(runtime: *mut RawRuntime);
    fn rc_runtime_activate_achievement(
        runtime: *mut RawRuntime,
        id: u32,
        condition: *const c_char,
        lua: *mut c_void,
        lua_functions: c_int,
    ) -> c_int;
    fn rc_runtime_deactivate_achievement(runtime: *mut RawRuntime, id: u32);
    fn rc_runtime_get_achievement(runtime: *const RawRuntime, id: u32) -> *const Trigger;
    fn rc_runtime_validate_addresses(
        runtime: *mut RawRuntime,
        on_event: OnEvent,
        has_address: HasAddress,
    );
    fn rc_runtime_get_achievement_measured(
        runtime: *const RawRuntime,
        id: u32,
        value: *mut c_uint,
        target: *mut c_uint,
    ) -> c_int;
    fn rc_runtime_do_frame(
        runtime: *mut RawRuntime,
        on_event: OnEvent,
        peek: Peek,
        reader: *mut c_void,
        lua: *mut c_void,
    );
}

type AddressTest<'a> = &'a dyn Fn(u32) -> bool;

thread_local! {
    /// The achievements that the call under way ends: `rcheevos` gives its handler of
    /// events nothing that tells one runtime from another.
    static ENDED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// What answers [`has_address`] during a call, for the same reason.
    static ADDRESS_TEST: Cell<Option<AddressTest<'static>>> = const { Cell::new(None) };
}

/// A condition that this version of `rcheevos` does not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotUnderstood;

/// How far a player is from an achievement that counts something: out of 100 when its
/// author wants a percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub value: u32,
    pub target: u32,
}

/// The achievements that are watched in a game.
pub struct Runtime(NonNull<RawRuntime>);

impl Runtime {
    #[expect(clippy::new_without_default, reason = "it allocates")]
    pub fn new() -> Self {
        // SAFETY: the call has no precondition.
        match NonNull::new(unsafe { rc_runtime_alloc() }) {
            Some(runtime) => Self(runtime),
            None => handle_alloc_error(Layout::new::<RawRuntime>()),
        }
    }

    pub fn watch(&mut self, id: u32, condition: &str) -> Result<(), NotUnderstood> {
        let condition = CString::new(condition).map_err(|_| NotUnderstood)?;
        // SAFETY: the runtime is alive, and the condition, which ends with a zero, is read
        // during the call only.
        let result = unsafe {
            rc_runtime_activate_achievement(
                self.0.as_ptr(),
                id,
                condition.as_ptr(),
                ptr::null_mut(),
                0,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(NotUnderstood)
        }
    }

    /// Evaluates a frame and returns what it unlocked, which is then no longer watched.
    ///
    /// `read` copies the bytes of the console's memory from an address on, over zeros.
    pub fn frame<R: Fn(u32, &mut [u8])>(&mut self, read: &R) -> Vec<u32> {
        // SAFETY: the runtime is alive, `peek::<R>` is given the reader it expects, alive
        // during the call, and neither of the two functions comes back into the runtime.
        unsafe {
            rc_runtime_do_frame(
                self.0.as_ptr(),
                on_event,
                peek::<R>,
                ptr::from_ref(read).cast_mut().cast(),
                ptr::null_mut(),
            );
        }
        self.stop_watching_ended()
    }

    /// Stops watching the achievements whose condition names an address that the console's
    /// memory does not have, and returns them.
    pub fn keep_those_with(&mut self, has: &dyn Fn(u32) -> bool) -> Vec<u32> {
        // SAFETY: only the lifetime changes, and the test is taken back before this function
        // returns.
        let test = unsafe { std::mem::transmute::<AddressTest<'_>, AddressTest<'static>>(has) };
        ADDRESS_TEST.set(Some(test));
        // SAFETY: the runtime is alive, and neither of the two functions comes back into it.
        unsafe { rc_runtime_validate_addresses(self.0.as_ptr(), on_event, has_address) };
        ADDRESS_TEST.set(None);
        self.stop_watching_ended()
    }

    fn stop_watching_ended(&mut self) -> Vec<u32> {
        let ended = ENDED.take();
        for id in &ended {
            // SAFETY: the runtime is alive.
            unsafe { rc_runtime_deactivate_achievement(self.0.as_ptr(), *id) };
        }
        ended
    }

    /// `None` for an achievement that counts nothing, or is not watched.
    pub fn measured(&self, id: u32) -> Option<Measured> {
        let (mut value, mut target) = (0, 0);
        // SAFETY: the runtime is alive, and both results are written during the call only.
        unsafe {
            rc_runtime_get_achievement_measured(self.0.as_ptr(), id, &mut value, &mut target);
        }
        if target == 0 {
            return None;
        }
        // SAFETY: the achievement was just found, so it is there until the runtime changes.
        let as_percent =
            unsafe { (*rc_runtime_get_achievement(self.0.as_ptr(), id)).measured_as_percent != 0 };
        Some(if as_percent {
            let percent = u64::from(value.min(target)) * 100 / u64::from(target);
            Measured {
                value: percent as u32,
                target: 100,
            }
        } else {
            Measured { value, target }
        })
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: the runtime is alive and nothing uses it after this.
        unsafe { rc_runtime_destroy(self.0.as_ptr()) }
    }
}

extern "C" fn on_event(event: *const Event) {
    // SAFETY: `rcheevos` passes an event that lives during the call.
    let event = unsafe { &*event };
    if matches!(event.kind, TRIGGERED | DISABLED) {
        ENDED.with_borrow_mut(|ended| ended.push(event.id));
    }
}

extern "C" fn has_address(address: u32) -> c_int {
    c_int::from(ADDRESS_TEST.get().is_some_and(|has| has(address)))
}

extern "C" fn peek<R: Fn(u32, &mut [u8])>(address: u32, count: u32, reader: *mut c_void) -> u32 {
    // SAFETY: `Runtime::frame` passes a reader of this type, which it borrows meanwhile.
    let read = unsafe { &*reader.cast::<R>() };
    let mut bytes = [0; 4];
    read(address, &mut bytes[..count.min(4) as usize]);
    u32::from_le_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A memory where `byte` gives what is at each address.
    fn memory(byte: impl Fn(u32) -> u8) -> impl Fn(u32, &mut [u8]) {
        move |address, bytes| {
            for (at, read) in (address..).zip(bytes) {
                *read = byte(at);
            }
        }
    }

    #[test]
    fn an_achievement_is_unlocked_once_when_its_condition_becomes_true() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(u32::MAX, "0xH0002=5"), Ok(()));
        assert!(runtime.frame(&memory(|_| 0)).is_empty());
        let reached = memory(|address| if address == 2 { 5 } else { 0 });
        assert_eq!(runtime.frame(&reached), [u32::MAX]);
        assert!(runtime.frame(&memory(|_| 0)).is_empty());
        assert!(runtime.frame(&reached).is_empty());
    }

    #[test]
    fn a_condition_true_from_the_start_waits_to_be_false() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(1, "0xH0002=5"), Ok(()));
        assert!(runtime.frame(&memory(|_| 5)).is_empty());
        assert!(runtime.frame(&memory(|_| 0)).is_empty());
        assert_eq!(runtime.frame(&memory(|_| 5)), [1]);
    }

    #[test]
    fn several_bytes_are_read_with_the_lowest_first() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(1, "0xX0004=67305985"), Ok(()));
        runtime.frame(&memory(|_| 0));
        let bytes = memory(|address| match address {
            4..=7 => (address - 3) as u8,
            _ => 0,
        });
        assert_eq!(runtime.frame(&bytes), [1]);
    }

    #[test]
    fn what_an_achievement_counts_is_told() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(1, "M:0xH0001>=100"), Ok(()));
        assert_eq!(runtime.watch(2, "0xH0001=99"), Ok(()));
        runtime.frame(&memory(|_| 0));
        runtime.frame(&memory(|_| 37));
        let expected = Measured {
            value: 37,
            target: 100,
        };
        assert_eq!(runtime.measured(1), Some(expected));
        assert_eq!(runtime.measured(2), None);
        assert_eq!(runtime.measured(3), None);
    }

    #[test]
    fn what_is_counted_in_percent_is_told_so() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(1, "G:0xH0001>=200"), Ok(()));
        runtime.frame(&memory(|_| 0));
        runtime.frame(&memory(|_| 50));
        let expected = Measured {
            value: 25,
            target: 100,
        };
        assert_eq!(runtime.measured(1), Some(expected));
    }

    #[test]
    fn a_condition_about_missing_memory_is_never_met() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(1, "0xH0001=1_0xH0009=0"), Ok(()));
        assert_eq!(runtime.watch(2, "0xH0001=1"), Ok(()));
        assert_eq!(runtime.keep_those_with(&|address| address < 8), [1]);
        assert!(runtime.keep_those_with(&|address| address < 8).is_empty());
        runtime.frame(&memory(|_| 0));
        let reached = memory(|address| u8::from(address == 1));
        assert_eq!(runtime.frame(&reached), [2]);
    }

    #[test]
    fn a_condition_that_makes_no_sense_is_refused_and_the_others_stay() {
        let mut runtime = Runtime::new();
        assert_eq!(runtime.watch(1, "0xH0001=1"), Ok(()));
        assert_eq!(runtime.watch(2, "what is this"), Err(NotUnderstood));
        assert_eq!(runtime.watch(3, "0xH0001=1\0"), Err(NotUnderstood));
        runtime.frame(&memory(|_| 0));
        assert_eq!(runtime.frame(&memory(|_| 1)), [1]);
    }
}
