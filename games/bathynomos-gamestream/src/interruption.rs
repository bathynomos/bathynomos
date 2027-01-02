//! Giving up what waits for a computer, from another thread.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::library::Library;

/// Ends the requests and the opening of a stream that it was given to, now or later. Each of
/// its copies does.
#[derive(Clone, Default)]
pub struct Interruption(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    is_asked: bool,
    /// While it opens a stream.
    library: Option<Arc<Library>>,
}

impl Interruption {
    /// Returns at once. What waits ends within a second or so.
    pub fn ask(&self) {
        let mut state = self.state();
        state.is_asked = true;
        state.interrupt_library();
    }

    pub fn is_asked(&self) -> bool {
        self.state().is_asked
    }

    /// `library` starts to open a stream.
    pub(crate) fn opening(&self, library: Arc<Library>) {
        self.state().library = Some(library);
    }

    /// The library forgot what was asked before it started: it is told again.
    pub(crate) fn started(&self) {
        let state = self.state();
        if state.is_asked {
            state.interrupt_library();
        }
    }

    /// The library has opened the stream, or failed to.
    pub(crate) fn opened(&self) {
        self.state().library = None;
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn interrupt_library(&self) {
        if let Some(library) = &self.library {
            library.interrupt();
        }
    }
}
