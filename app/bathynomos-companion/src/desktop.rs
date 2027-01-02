//! What the app gives to the desktop of the system, and what it asks of it.

#![allow(unsafe_code)]

use cxx_qt_lib::{QSize, QString};

#[cxx::bridge(namespace = "bathynomos::companion")]
mod ffi {
    // SAFETY: declared with the headers that define them; both are called once Qt has started,
    // and the first copies what it is given.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qsize.h");
        #[namespace = ""]
        type QSize = cxx_qt_lib::QSize;
        include!("cxx-qt-lib/qstring.h");
        #[namespace = ""]
        type QString = cxx_qt_lib::QString;

        include!("bathynomos-companion/desktop.h");
        #[rust_name = "set_window_icon"]
        fn setWindowIcon(path: &QString);
        fn room() -> QSize;
    }
}

const ICON: &str = ":/qt/qml/BathynomOS/Companion/assets/app/bathynomos-companion.svg";

/// Shows the icon of the app in the bars and the lists of windows, once Qt has started.
pub fn show_icon() {
    ffi::set_window_icon(&QString::from(ICON));
}

/// What the main screen leaves to a window, once Qt has started.
pub fn room() -> QSize {
    ffi::room()
}
