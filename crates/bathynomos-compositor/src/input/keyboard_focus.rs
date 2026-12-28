//! Where the keys go, and what a program knows of it (ADR 0011): one that home
//! or an overlay takes the keyboard from keeps the focus, with every key
//! released.

use std::borrow::Cow;
use std::collections::HashSet;

use smithay::backend::input::KeyState;
use smithay::input::Seat;
use smithay::input::keyboard::{KeyboardTarget, Keycode, KeysymHandle, ModifiersState};
use smithay::reexports::wayland_protocols_misc::zwp_input_method_v2::server::zwp_input_method_v2::ZwpInputMethodV2;
use smithay::reexports::wayland_server::protocol::wl_keyboard::{self, WlKeyboard};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, Resource};
use smithay::utils::{IsAlive, Serial};
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::text_input::TextInputSeat;

use crate::input::monotonic_ms;
use crate::state::{Bathynomos, State};

#[derive(Debug, Clone, PartialEq)]
pub enum KeyboardFocus {
    Shell {
        surface: WlSurface,
        /// The surface of a program that still has the focus, as far as the
        /// program knows.
        behind: Option<WlSurface>,
    },
    Program(WlSurface),
}

/// A keyboard of the program with the focus, and the keys that the program
/// knows to be pressed on it.
#[derive(Debug)]
pub struct ProgramKeyboard {
    keyboard: WlKeyboard,
    pressed: HashSet<Keycode>,
}

impl KeyboardFocus {
    /// The surface that has the focus, as far as its program knows.
    pub fn program(&self) -> Option<&WlSurface> {
        match self {
            KeyboardFocus::Shell { behind, .. } => behind.as_ref(),
            KeyboardFocus::Program(surface) => Some(surface),
        }
    }

    /// The surface that receives the keys.
    fn surface(&self) -> &WlSurface {
        let (KeyboardFocus::Shell { surface, .. } | KeyboardFocus::Program(surface)) = self;
        surface
    }

    fn is_program(&self) -> bool {
        matches!(self, KeyboardFocus::Program(_))
    }
}

impl Bathynomos {
    /// Follows a keyboard that `client` just bound. If it has the focus,
    /// Smithay told it of every key that is pressed.
    pub fn keyboard_bound(&mut self, client: &Client) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let has_focus = keyboard.current_focus().is_some_and(|focus| {
            focus.is_program() && focus.surface().client().as_ref() == Some(client)
        });
        if has_focus {
            let pressed = keyboard.pressed_keys();
            self.follow_program_keyboards(keyboard.client_keyboards(client).collect(), &pressed);
        }
    }

    /// Follows those of `keyboards` that are new, on which the program knows
    /// `pressed` to be pressed. Returns them.
    fn follow_program_keyboards(
        &mut self,
        mut keyboards: Vec<WlKeyboard>,
        pressed: &HashSet<Keycode>,
    ) -> Vec<WlKeyboard> {
        let known = &mut self.program_keyboards;
        known.retain(|known| known.keyboard.is_alive());
        keyboards.retain(|keyboard| known.iter().all(|known| known.keyboard != *keyboard));
        known.extend(keyboards.iter().map(|keyboard| ProgramKeyboard {
            keyboard: keyboard.clone(),
            pressed: pressed.clone(),
        }));
        keyboards
    }

    /// Whether the shell types into programs. Smithay tells text inputs of the
    /// focus only then.
    fn has_input_method(&self) -> bool {
        let Some(client) = self.shell.as_ref().and_then(Resource::client) else {
            return false;
        };
        let mut found = false;
        let listed = (self.display_handle.backend_handle())
            .with_all_objects_for(client.id(), |object| {
                found |= object.interface().name == ZwpInputMethodV2::interface().name
            });
        listed.is_ok() && found
    }

    /// Tells the program of `surface` that it has the focus, on the keyboards
    /// where it does not know it.
    fn give_program_focus(&mut self, surface: &WlSurface, serial: Serial) {
        let (Some(keyboard), Some(client)) = (self.seat.get_keyboard(), surface.client()) else {
            return;
        };
        let keyboards = keyboard.client_keyboards(&client).collect();
        for keyboard in self.follow_program_keyboards(keyboards, &HashSet::new()) {
            keyboard.enter(serial.into(), surface, Vec::new());
        }
    }

    /// Tells the program of `surface`, which is behind the shell, that it lost
    /// the focus.
    fn take_program_focus(&mut self, surface: &WlSurface, serial: Serial) {
        for known in self.program_keyboards.drain(..) {
            if surface.is_alive() {
                known.keyboard.leave(serial.into(), surface);
            }
        }
    }
}

/// Takes the keys and the text from the program of `surface`, and leaves it the
/// focus.
fn set_aside(
    surface: &WlSurface,
    seat: &Seat<State>,
    state: &mut State,
    mut modifiers: ModifiersState,
    serial: Serial,
) {
    for known in &mut state.bathynomos.program_keyboards {
        for key in known.pressed.drain() {
            let released = wl_keyboard::KeyState::Released;
            known
                .keyboard
                .key(serial.into(), monotonic_ms(), key.raw() - 8, released);
        }
    }
    modifiers.serialized.depressed = 0;
    modifiers.serialized.latched = 0;
    KeyboardTarget::<State>::modifiers(surface, seat, state, modifiers, serial);
    if state.bathynomos.has_input_method() {
        seat.text_input().leave();
    }
    seat.text_input().set_focus(None);
}

/// Gives the keys and the text back to the program of `surface`.
fn take_back(surface: &WlSurface, seat: &Seat<State>, state: &mut State, serial: Serial) {
    state.bathynomos.give_program_focus(surface, serial);
    seat.text_input().set_focus(Some(surface.clone()));
    if state.bathynomos.has_input_method() {
        seat.text_input().enter();
    }
}

impl IsAlive for KeyboardFocus {
    fn alive(&self) -> bool {
        self.surface().alive()
    }
}

impl WaylandFocus for KeyboardFocus {
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        Some(Cow::Borrowed(self.surface()))
    }
}

impl KeyboardTarget<State> for KeyboardFocus {
    fn enter(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        keys: Vec<KeysymHandle<'_>>,
        serial: Serial,
    ) {
        let pressed = keys.iter().map(KeysymHandle::raw_code).collect();
        KeyboardTarget::<State>::enter(self.surface(), seat, state, keys, serial);
        match self {
            KeyboardFocus::Program(surface) => {
                if let (Some(keyboard), Some(client)) = (seat.get_keyboard(), surface.client()) {
                    let keyboards = keyboard.client_keyboards(&client).collect();
                    (state.bathynomos).follow_program_keyboards(keyboards, &pressed);
                }
            }
            KeyboardFocus::Shell { behind, .. } => {
                if let Some(program) = behind {
                    state.bathynomos.give_program_focus(program, serial);
                }
            }
        }
    }

    fn leave(&self, seat: &Seat<State>, state: &mut State, serial: Serial) {
        KeyboardTarget::<State>::leave(self.surface(), seat, state, serial);
        match self {
            KeyboardFocus::Program(_) => state.bathynomos.program_keyboards.clear(),
            KeyboardFocus::Shell { behind, .. } => {
                if let Some(program) = behind {
                    state.bathynomos.take_program_focus(program, serial);
                }
            }
        }
    }

    /// A program is not told of the release of a key that was pressed for the
    /// shell, or whose release it was told of as the shell took the keyboard.
    fn key(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        key: KeysymHandle<'_>,
        key_state: KeyState,
        serial: Serial,
        time: u32,
    ) {
        let surface = match self {
            KeyboardFocus::Shell { surface, .. } => surface,
            KeyboardFocus::Program(_) => {
                let code = key.raw_code();
                for known in &mut state.bathynomos.program_keyboards {
                    let is_news = match key_state {
                        KeyState::Pressed => known.pressed.insert(code),
                        KeyState::Released => known.pressed.remove(&code),
                    };
                    if is_news {
                        (known.keyboard).key(serial.into(), time, code.raw() - 8, key_state.into());
                    }
                }
                return;
            }
        };
        surface.key(seat, state, key, key_state, serial, time);
    }

    fn modifiers(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        modifiers: ModifiersState,
        serial: Serial,
    ) {
        self.surface().modifiers(seat, state, modifiers, serial);
    }

    fn replace(
        &self,
        replaced: KeyboardFocus,
        seat: &Seat<State>,
        state: &mut State,
        keys: Vec<KeysymHandle<'_>>,
        modifiers: ModifiersState,
        serial: Serial,
    ) {
        let kept = self
            .program()
            .filter(|program| replaced.program() == Some(program));
        match (self, &replaced, kept) {
            (KeyboardFocus::Shell { surface, .. }, KeyboardFocus::Program(_), Some(program)) => {
                set_aside(program, seat, state, modifiers, serial);
                KeyboardTarget::<State>::enter(surface, seat, state, keys, serial);
            }
            (KeyboardFocus::Program(_), KeyboardFocus::Shell { surface, .. }, Some(program)) => {
                KeyboardTarget::<State>::leave(surface, seat, state, serial);
                take_back(program, seat, state, serial);
            }
            (_, _, Some(_)) if self.surface() != replaced.surface() => {
                KeyboardTarget::<State>::leave(replaced.surface(), seat, state, serial);
                KeyboardTarget::<State>::enter(self.surface(), seat, state, keys, serial);
            }
            _ if self.surface() == replaced.surface() => {
                if let Some(program) = replaced.program() {
                    state.bathynomos.take_program_focus(program, serial);
                }
                if let Some(program) = self.program() {
                    state.bathynomos.give_program_focus(program, serial);
                }
            }
            _ => {
                replaced.leave(seat, state, serial);
                self.enter(seat, state, keys, serial);
            }
        }
        self.modifiers(seat, state, modifiers, serial);
    }
}
