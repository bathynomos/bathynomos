//! The QML singletons that serve the vendored art, `Icons` and `Glyphs` the
//! path data of the icons (`crate::icons`) and button glyphs
//! (`crate::glyphs`), `QrCodes` the modules of the QR codes (`crate::qr_code`), the enums of a controller, `Controller`. The crate's
//! unsafe code is here, in `crate::panels_bridge`, `crate::text_entry_bridge` and in `init`.

#![allow(unsafe_code)]

#[cxx_qt::bridge]
pub mod ffi {
    // SAFETY: types from cxx-qt-lib, declared with the headers that define
    // them.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
    }

    // Reached in QML as `Controller.<value>`; value names are unique across the
    // enums.
    #[qml_element]
    qnamespace!("hearth::Controller");

    /// A button of the player's controller, by its place.
    #[qenum]
    #[namespace = "hearth::Controller"]
    enum ControllerButton {
        BottomButton,
        RightButton,
        TopButton,
        LeftButton,
        L1Button,
        R1Button,
        L2Button,
        R2Button,
        L3Button,
        R3Button,
        SelectButton,
        StartButton,
        DpadUpButton,
        DpadDownButton,
        DpadLeftButton,
        DpadRightButton,
        HomeButton,
    }

    /// The labels printed on the face buttons of a controller; `Position` when
    /// they are unknown, and `Remote` for the remote of a television, which
    /// the hints draw no button of. The shell asserts that the others match
    /// `hearth_shell_v1.button_labels`.
    #[qenum]
    #[namespace = "hearth::Controller"]
    enum ButtonLabels {
        Position,
        Xbox,
        PlayStation,
        Nintendo,
        Remote,
    }

    /// The direction of a move that reached an edge; `InPlace` for a press
    /// with nothing to do.
    #[qenum]
    #[namespace = "hearth::Controller"]
    enum Direction {
        Up,
        Down,
        Left,
        Right,
        InPlace,
    }

    // SAFETY: the declarations below are generated into C++ by cxx-qt and
    // implemented in Rust in this file.
    #[auto_cxx_name]
    #[namespace = "hearth"]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, view_box_size, READ = view_box_size, CONSTANT)]
        type Icons = super::IconsRust;

        /// The width and height of every icon's view box.
        fn view_box_size(self: &Icons) -> i32;

        /// The SVG path data of a Phosphor icon; empty for an icon
        /// that is not vendored.
        #[qinvokable]
        fn path(self: &Icons, name: &QString) -> QString;

        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, margin, READ = margin, CONSTANT)]
        #[qproperty(i32, drawing_size, READ = drawing_size, CONSTANT)]
        type Glyphs = super::GlyphsRust;

        /// The margin around every glyph's drawing.
        fn margin(self: &Glyphs) -> i32;

        /// The width and height of every glyph's drawing.
        fn drawing_size(self: &Glyphs) -> i32;

        /// The SVG path data of a Kenney glyph; empty for a glyph that is
        /// not vendored.
        #[qinvokable]
        #[cxx_name = "path"]
        fn glyph_path(self: &Glyphs, name: &QString) -> QString;

        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type QrCodes = super::QrCodesRust;

        /// The side of the code that reads `text`, in modules, with the light
        /// margin it needs; 0 for a text too long for one.
        #[qinvokable]
        fn side(self: &QrCodes, text: &QString) -> i32;

        /// Its dark modules, by those side by side: the left, the top and the
        /// length of each run, one after the other.
        #[qinvokable]
        fn runs(self: &QrCodes, text: &QString) -> QList_i32;
    }
}

pub use ffi::{ButtonLabels, ControllerButton, Direction};

use cxx_qt_lib::{QList, QString};

use crate::{glyphs, icons, qr_code};

#[derive(Default)]
pub struct IconsRust;

impl ffi::Icons {
    fn view_box_size(&self) -> i32 {
        icons::VIEW_BOX_SIZE
    }

    fn path(&self, name: &QString) -> QString {
        icons::path(&name.to_string())
            .map(QString::from)
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub struct GlyphsRust;

impl ffi::Glyphs {
    fn margin(&self) -> i32 {
        glyphs::MARGIN
    }

    fn drawing_size(&self) -> i32 {
        glyphs::DRAWING_SIZE
    }

    fn glyph_path(&self, name: &QString) -> QString {
        glyphs::path(&name.to_string())
            .map(QString::from)
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub struct QrCodesRust;

impl ffi::QrCodes {
    fn side(&self, text: &QString) -> i32 {
        qr_code::drawing(&text.to_string()).unwrap_or_default().side
    }

    fn runs(&self, text: &QString) -> QList<i32> {
        let drawing = qr_code::drawing(&text.to_string()).unwrap_or_default();
        let runs = drawing.runs.iter();
        QList::from(
            runs.flat_map(|run| [run.left, run.top, run.length])
                .collect::<Vec<_>>(),
        )
    }
}
