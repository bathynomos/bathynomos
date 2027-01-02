//! The icon of the app in the bars and the lists of windows of the system.

#![allow(unsafe_code)]

use cxx_qt_lib::QString;

#[cxx::bridge(namespace = "bathynomos::companion")]
mod ffi {
    // SAFETY: declared with the headers that define them; the function copies what it is given.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        #[namespace = ""]
        type QString = cxx_qt_lib::QString;

        include!("bathynomos-companion/window_icon.h");
        #[rust_name = "set_window_icon"]
        fn setWindowIcon(path: &QString);
    }
}

const ICON: &str = ":/qt/qml/BathynomOS/Companion/assets/app/bathynomos-companion.svg";

/// Shows it, once Qt has started.
pub fn show() {
    ffi::set_window_icon(&QString::from(ICON));
}
