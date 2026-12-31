//! A sound card for the tests, without hardware: a device with one route,
//! which a client of the server exports as WirePlumber does for those of ALSA.
#![allow(unsafe_code)]

use std::ffi::{c_int, c_void};
use std::path::Path;
use std::ptr;
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, anyhow, ensure};
use pipewire as pw;
use pw::spa::param::ParamType;
use pw::spa::pod::Pod;
use pw::spa::sys as spa_sys;

use super::{CARD_CLASS, Level, Port, Route, bytes, object, route_object, route_of};

pub const NAME: &str = "bathynomos-test-card";
/// The `card.profile.device` that the route serves.
pub const POSITION: i32 = 1;

/// A card that is plugged in, until [`TestCard::unplug`].
pub struct TestCard {
    unplug: pw::channel::Sender<()>,
    thread: Option<JoinHandle<Result<()>>>,
}

impl TestCard {
    /// Plugs it into the server at `socket`, with its route at `level`.
    pub fn plug(socket: &Path, level: Level) -> Self {
        let (unplug, unplugged) = pw::channel::channel();
        let socket = socket.to_owned();
        let thread = thread::spawn(move || export(&socket, level, unplugged));
        Self {
            unplug,
            thread: Some(thread),
        }
    }

    pub fn unplug(mut self) -> Result<()> {
        // A thread that failed says why below.
        let _ = self.unplug.send(());
        let thread = self.thread.take().context("already unplugged")?;
        thread
            .join()
            .map_err(|_| anyhow!("the card's thread panicked"))?
    }
}

fn export(socket: &Path, level: Level, unplugged: pw::channel::Receiver<()>) -> Result<()> {
    pw::init();
    let main_loop = pw::main_loop::MainLoopRc::new(None)?;
    let _attached = unplugged.attach(main_loop.loop_(), {
        let main_loop = main_loop.clone();
        move |()| main_loop.quit()
    });
    let context = pw::context::ContextRc::new(&main_loop, None)?;
    let remote = socket.to_str().context("not a socket's path")?;
    // It outlives the connection, which calls it.
    let served = Box::into_raw(Box::new(Served::new(level)));
    let result = (|| {
        let core = context.connect_rc(Some(pw::properties::properties! {
            *pw::keys::REMOTE_NAME => remote
        }))?;
        let props = pw::properties::properties! {
            *pw::keys::MEDIA_CLASS => CARD_CLASS,
            *pw::keys::DEVICE_NAME => NAME,
            *pw::keys::DEVICE_DESCRIPTION => NAME,
        };
        // SAFETY: `served` starts with an `spa_device` whose methods and data
        // stay valid until it is freed below, once `core` is gone; `props` is
        // written to the server before the call returns.
        let proxy = unsafe {
            let device = &raw mut (*served).device;
            let funcs = &raw const (*served).methods;
            (*device).iface.cb.funcs = funcs.cast();
            (*device).iface.cb.data = served.cast();
            pw::sys::pw_core_export(
                core.as_raw_ptr(),
                spa_sys::SPA_TYPE_INTERFACE_Device.as_ptr().cast(),
                props.dict().as_raw_ptr(),
                device.cast(),
                0,
            )
        };
        ensure!(!proxy.is_null(), "the card is not exported");
        main_loop.run();
        Ok(())
    })();
    // SAFETY: it comes from `Box::into_raw`, and the connection that called it
    // ended with the closure above.
    drop(unsafe { Box::from_raw(served) });
    result
}

/// The device as the library of PipeWire calls it, on the thread of its loop.
#[repr(C)]
struct Served {
    device: spa_sys::spa_device,
    methods: spa_sys::spa_device_methods,
    /// Whom to tell: the proxy that sends to the server.
    events: *const spa_sys::spa_device_events,
    listener: *mut c_void,
    route: Route,
    /// Flips at each change of the route.
    serial: u32,
}

impl Served {
    fn new(level: Level) -> Self {
        Self {
            device: spa_sys::spa_device {
                iface: spa_sys::spa_interface {
                    type_: spa_sys::SPA_TYPE_INTERFACE_Device.as_ptr().cast(),
                    version: spa_sys::SPA_VERSION_DEVICE,
                    cb: spa_sys::spa_callbacks {
                        funcs: ptr::null(),
                        data: ptr::null_mut(),
                    },
                },
            },
            methods: spa_sys::spa_device_methods {
                version: spa_sys::SPA_VERSION_DEVICE_METHODS,
                add_listener: Some(add_listener),
                sync: Some(sync),
                enum_params: Some(enum_params),
                set_param: Some(set_param),
            },
            events: ptr::null(),
            listener: ptr::null_mut(),
            route: Route {
                index: 0,
                level,
                port: Port::Other,
            },
            serial: 0,
        }
    }

    /// Tells that the route is another; the server then asks for it.
    fn tell(&self) {
        let mut params = [spa_sys::spa_param_info {
            id: ParamType::Route.as_raw(),
            flags: spa_sys::SPA_PARAM_INFO_READWRITE | self.serial,
            user: 0,
            seq: 0,
            padding: [0; 4],
        }];
        let info = spa_sys::spa_device_info {
            version: spa_sys::SPA_VERSION_DEVICE_INFO,
            change_mask: spa_sys::SPA_DEVICE_CHANGE_MASK_PARAMS.into(),
            flags: 0,
            props: ptr::null(),
            params: params.as_mut_ptr(),
            n_params: 1,
        };
        // SAFETY: `add_listener` set the events and their data, valid for as
        // long as the connection; `info` lives through the call.
        unsafe {
            if let Some(tell) = self.events.as_ref().and_then(|events| events.info) {
                tell(self.listener, &info);
            }
        }
    }

    fn answer(&self, seq: c_int, type_: u32, result: *const c_void) {
        // SAFETY: as in `tell`; `result` is of the type that `type_` names, or
        // null for a type of 0.
        unsafe {
            if let Some(answer) = self.events.as_ref().and_then(|events| events.result) {
                answer(self.listener, seq, 0, type_, result);
            }
        }
    }
}

/// The hook stays unlinked, which its removal allows: only one listener comes,
/// the proxy, for as long as the connection.
unsafe extern "C" fn add_listener(
    served: *mut c_void,
    _: *mut spa_sys::spa_hook,
    events: *const spa_sys::spa_device_events,
    listener: *mut c_void,
) -> c_int {
    // SAFETY: the data of the methods is the `Served`, only used on this thread.
    let served = unsafe { &mut *served.cast::<Served>() };
    served.events = events;
    served.listener = listener;
    served.tell();
    0
}

unsafe extern "C" fn sync(served: *mut c_void, seq: c_int) -> c_int {
    // SAFETY: as in `add_listener`.
    unsafe { &*served.cast::<Served>() }.answer(seq, 0, ptr::null());
    0
}

unsafe extern "C" fn enum_params(
    served: *mut c_void,
    seq: c_int,
    id: u32,
    index: u32,
    _: u32,
    _: *const spa_sys::spa_pod,
) -> c_int {
    // SAFETY: as in `add_listener`.
    let served = unsafe { &*served.cast::<Served>() };
    if id != ParamType::Route.as_raw() || index > 0 {
        return 0;
    }
    let Ok(route) = bytes(route_object(POSITION, served.route.clone())) else {
        return -libc::EINVAL;
    };
    let Some(route) = Pod::from_bytes(&route) else {
        return -libc::EINVAL;
    };
    let result = spa_sys::spa_result_device_params {
        id,
        index: 0,
        next: 1,
        param: route.as_raw_ptr(),
    };
    served.answer(
        seq,
        spa_sys::SPA_RESULT_TYPE_DEVICE_PARAMS,
        (&raw const result).cast(),
    );
    0
}

unsafe extern "C" fn set_param(
    served: *mut c_void,
    id: u32,
    _: u32,
    param: *const spa_sys::spa_pod,
) -> c_int {
    if id != ParamType::Route.as_raw() || param.is_null() {
        return -libc::EINVAL;
    }
    // SAFETY: as in `add_listener`; `param` is a whole pod, not null.
    let (served, param) = unsafe { (&mut *served.cast::<Served>(), Pod::from_raw(param)) };
    let Some((POSITION, route)) = object(param).as_ref().and_then(route_of) else {
        return -libc::EINVAL;
    };
    served.route.level = route.level;
    served.serial ^= spa_sys::SPA_PARAM_INFO_SERIAL;
    served.tell();
    0
}
