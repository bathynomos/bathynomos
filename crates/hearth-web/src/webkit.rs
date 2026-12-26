//! The part of WPE WebKit that shows one page, full screen, on the Wayland display of the
//! program. The declarations are those of its headers, version 2.54.

// The objects come from the library and are what its headers say.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::ptr;

use anyhow::{Context, Result};
use glib::object::ObjectExt;
use glib::translate::{
    FromGlibPtrFull, FromGlibPtrNone, IntoGlib, ToGlibPtr, from_glib, from_glib_full,
};
use glib::value::{ToValue, Value};
use glib::{EnumValue, Object, ffi, gobject_ffi};
use gobject_ffi::GObject;

type AsyncReady = unsafe extern "C" fn(*mut GObject, *mut c_void, *mut c_void);

#[link(name = "WPEWebKit-2.0")]
unsafe extern "C" {
    fn wpe_display_wayland_new() -> *mut GObject;
    fn wpe_display_wayland_connect(
        display: *mut GObject,
        name: *const c_char,
        error: *mut *mut ffi::GError,
    ) -> ffi::gboolean;
    fn wpe_view_get_toplevel(view: *mut GObject) -> *mut GObject;
    fn wpe_view_get_height(view: *mut GObject) -> c_int;
    fn wpe_view_set_visible(view: *mut GObject, visible: ffi::gboolean);
    fn wpe_toplevel_fullscreen(toplevel: *mut GObject) -> ffi::gboolean;

    fn webkit_web_context_get_default() -> *mut GObject;
    fn webkit_web_context_set_preferred_languages(
        context: *mut GObject,
        languages: *const *const c_char,
    );
    fn webkit_network_session_new_ephemeral() -> *mut GObject;
    fn webkit_web_view_get_type() -> ffi::GType;
    fn webkit_web_view_get_wpe_view(view: *mut GObject) -> *mut GObject;
    fn webkit_web_view_set_zoom_level(view: *mut GObject, zoom: c_double);
    fn webkit_web_view_load_uri(view: *mut GObject, address: *const c_char);
    fn webkit_web_view_get_main_resource(view: *mut GObject) -> *mut GObject;
    fn webkit_web_resource_get_data(
        resource: *mut GObject,
        cancellable: *mut c_void,
        ready: AsyncReady,
        data: *mut c_void,
    );
    fn webkit_web_resource_get_data_finish(
        resource: *mut GObject,
        result: *mut c_void,
        length: *mut usize,
        error: *mut *mut ffi::GError,
    ) -> *mut u8;

    fn webkit_policy_decision_ignore(decision: *mut GObject);
    fn webkit_navigation_policy_decision_get_navigation_action(
        decision: *mut GObject,
    ) -> *mut c_void;
    fn webkit_navigation_action_get_request(action: *mut c_void) -> *mut GObject;
    fn webkit_response_policy_decision_get_request(decision: *mut GObject) -> *mut GObject;
    fn webkit_response_policy_decision_is_main_frame_main_resource(
        decision: *mut GObject,
    ) -> ffi::gboolean;
    fn webkit_uri_request_get_uri(request: *mut GObject) -> *const c_char;
}

/// The lines of the screen that a page is laid out for. It is made larger on one that has more,
/// which is seen from as far, and never smaller.
const LINES: c_int = 720;

/// A page, with nothing kept from an earlier one and nothing left after it.
#[derive(Clone)]
pub struct View {
    web: Object,
    window: Object,
}

/// How far the page that loads is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Load {
    /// It takes the place of the one before.
    Committed,
    Finished,
}

impl View {
    /// An empty one, whose pages are asked for in `language`. Its window, full screen, does not
    /// show yet.
    pub fn open(language: &str) -> Result<Self> {
        let language = CString::new(language)?;
        // SAFETY: the list ends with a null, and is copied; the context is that of the library.
        unsafe {
            let languages = [language.as_ptr(), ptr::null()];
            let context = webkit_web_context_get_default();
            webkit_web_context_set_preferred_languages(context, languages.as_ptr());
        }
        // SAFETY: a new display is the caller's; an error, when there is one, too.
        let display: Object = unsafe {
            let display = from_glib_full(wpe_display_wayland_new());
            let mut error = ptr::null_mut();
            let connected = wpe_display_wayland_connect(pointer(&display), ptr::null(), &mut error);
            if !from_glib::<_, bool>(connected) {
                return Err(glib::Error::from_glib_full(error)).context("no display");
            }
            display
        };
        // SAFETY: a new session is the caller's, and the type is that of an object.
        let (session, kind): (Object, glib::Type) = unsafe {
            (
                from_glib_full(webkit_network_session_new_ephemeral()),
                from_glib(webkit_web_view_get_type()),
            )
        };
        let web = Object::builder_with_type(kind)
            .property("display", &display)
            .property("network-session", &session)
            .build();
        // SAFETY: a view made with a display has a window there, and both stay its own.
        let window = unsafe {
            let window = webkit_web_view_get_wpe_view(pointer(&web));
            wpe_view_set_visible(window, ffi::GFALSE);
            wpe_toplevel_fullscreen(wpe_view_get_toplevel(window));
            Object::from_glib_none(window)
        };
        let view = web.downgrade();
        window.connect_local("resized", false, move |values| {
            let window: Object = values.first()?.get().ok()?;
            let web = view.upgrade()?;
            // SAFETY: both views are what they are taken for.
            unsafe {
                let height = wpe_view_get_height(pointer(&window)).max(LINES);
                let zoom = c_double::from(height) / c_double::from(LINES);
                webkit_web_view_set_zoom_level(pointer(&web), zoom);
            }
            None
        });
        web.connect_local("context-menu", false, |_| Some(true.to_value()));
        Ok(Self { web, window })
    }

    pub fn load(&self, address: &str) {
        load(&self.web, address);
    }

    /// Asks `shows` whether the page at an address takes the place of the present one. What
    /// would open in a window of its own opens here.
    pub fn connect_decide(&self, shows: impl Fn(&str) -> bool + 'static) {
        let view = self.web.downgrade();
        // A script asks for its windows so, and a link by the decision below.
        self.web.connect_local("create", false, move |values| {
            let web = view.upgrade()?;
            // SAFETY: the signal gives the action that asks for a window, which keeps its
            // request, for as long as it is handled.
            let address = unsafe {
                let action = gobject_ffi::g_value_get_boxed(values.get(1)?.to_glib_none().0);
                address_of(webkit_navigation_action_get_request(action))
            };
            open_here(&web, &address);
            Some(Value::from_type(web.type_()))
        });
        let view = self.web.downgrade();
        self.web
            .connect_local("decide-policy", false, move |values| {
                let decision: Object = values.get(1)?.get().ok()?;
                let (_, kind) = EnumValue::from_value(values.get(2)?)?;
                let is_refused = match kind.nick() {
                    "new-window-action" => {
                        // SAFETY: the decision is of the kind that has an action, whose request it
                        // keeps.
                        let address = unsafe {
                            let decision = pointer(&decision);
                            let action =
                                webkit_navigation_policy_decision_get_navigation_action(decision);
                            address_of(webkit_navigation_action_get_request(action))
                        };
                        open_here(&view.upgrade()?, &address);
                        true
                    }
                    "response" => {
                        // SAFETY: the decision is of the kind that has a response, and keeps its
                        // request.
                        let page = unsafe {
                            let decision = pointer(&decision);
                            let is_page =
                                webkit_response_policy_decision_is_main_frame_main_resource(
                                    decision,
                                );
                            from_glib::<_, bool>(is_page).then(|| {
                                address_of(webkit_response_policy_decision_get_request(decision))
                            })
                        };
                        page.is_some_and(|address| !shows(&address))
                    }
                    _ => false,
                };
                if is_refused {
                    // SAFETY: the decision is one, and nobody took it yet.
                    unsafe { webkit_policy_decision_ignore(pointer(&decision)) };
                }
                Some(is_refused.to_value())
            });
    }

    pub fn connect_load(&self, changed: impl Fn(Load) + 'static) {
        self.web
            .connect_local("load-changed", false, move |values| {
                let (_, event) = EnumValue::from_value(values.get(1)?)?;
                match event.nick() {
                    "committed" => changed(Load::Committed),
                    "finished" => changed(Load::Finished),
                    _ => {}
                }
                None
            });
    }

    /// Tells of a page that cannot be loaded, in place of which nothing shows.
    pub fn connect_failed(&self, failed: impl Fn() + 'static) {
        self.web.connect_local("load-failed", false, move |_| {
            failed();
            Some(true.to_value())
        });
    }

    /// Tells that what shows the pages stopped.
    pub fn connect_stopped(&self, stopped: impl Fn() + 'static) {
        self.web
            .connect_local("web-process-terminated", false, move |_| {
                stopped();
                None
            });
    }

    /// Tells that the page or the display closed the window.
    pub fn connect_closed(&self, closed: impl Fn() + Clone + 'static) {
        for (object, signal) in [(&self.web, "close"), (&self.window, "closed")] {
            let closed = closed.clone();
            object.connect_local(signal, false, move |_| {
                closed();
                None
            });
        }
    }

    pub fn set_visible(&self, is_visible: bool) {
        // SAFETY: the window is one.
        unsafe { wpe_view_set_visible(pointer(&self.window), is_visible.into_glib()) }
    }

    /// Reads the page that loaded, for `read`, which gets nothing when it cannot be read.
    pub fn read(&self, read: impl FnOnce(&[u8]) + 'static) {
        type Read = Box<dyn FnOnce(&[u8])>;

        unsafe extern "C" fn ready(resource: *mut GObject, result: *mut c_void, data: *mut c_void) {
            // SAFETY: `data` is what `read` gave, once; the content is the caller's, as long as
            // it says.
            unsafe {
                let read = Box::from_raw(data.cast::<Read>());
                let mut length = 0;
                let mut error = ptr::null_mut();
                let content =
                    webkit_web_resource_get_data_finish(resource, result, &mut length, &mut error);
                if content.is_null() {
                    ffi::g_clear_error(&mut error);
                    read(&[]);
                } else {
                    read(std::slice::from_raw_parts(content, length));
                    ffi::g_free(content.cast());
                }
            }
        }

        let read: Box<Read> = Box::new(Box::new(read));
        // SAFETY: a page that loaded has a resource, which lives until it was read.
        unsafe {
            let resource = webkit_web_view_get_main_resource(pointer(&self.web));
            let data = Box::into_raw(read).cast();
            webkit_web_resource_get_data(resource, ptr::null_mut(), ready, data);
        }
    }
}

/// Asks for the page at `address` in the view `web`.
fn load(web: &Object, address: &str) {
    let Ok(address) = CString::new(address) else {
        return;
    };
    // SAFETY: the view is one, and the address is copied.
    unsafe { webkit_web_view_load_uri(pointer(web), address.as_ptr()) }
}

/// Opens in the view `web` what would open in a window of its own. An empty window, which a
/// script means to fill, opens nowhere: it would take the place of the page.
fn open_here(web: &Object, address: &str) {
    if address.starts_with("https://") {
        load(web, address);
    }
}

fn pointer(object: &Object) -> *mut GObject {
    object.to_glib_none().0
}

/// The address of a request.
///
/// # Safety
/// `request` is a `WebKitURIRequest`.
unsafe fn address_of(request: *mut GObject) -> String {
    // SAFETY: a request has an address, a string that it keeps.
    let address = unsafe { CStr::from_ptr(webkit_uri_request_get_uri(request)) };
    address.to_string_lossy().into_owned()
}
