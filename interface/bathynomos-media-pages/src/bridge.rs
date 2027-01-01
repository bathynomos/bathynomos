//! The `MediaSpace` QObject, implemented in `crate::space`: its declarations to C++ are
//! unsafe code.

#![allow(unsafe_code)]

use crate::space::MediaSpaceRust;

#[cxx_qt::bridge]
pub mod ffi {
    // SAFETY: types from cxx-qt-lib, declared with the headers that define them.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qpoint.h");
        type QPoint = cxx_qt_lib::QPoint;
    }

    // SAFETY: cxx-qt-lib's helper constructs the object with its default constructor.
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[rust_name = "new_media_space"]
        fn make_unique() -> UniquePtr<MediaSpace>;
    }

    // The enums are reached in QML as `MediaSpace.<value>`; value names are unique
    // across them.

    /// The page that shows.
    #[qenum(MediaSpace)]
    enum Shown {
        HomeShows,
        MediumShows,
        TitleShows,
    }

    #[qenum(MediaSpace)]
    enum Medium {
        Films,
        Series,
        Music,
        Podcasts,
        Books,
    }

    /// What a section is about.
    #[qenum(MediaSpace)]
    enum Heading {
        Actions,
        Resumed,
        Next,
        New,
        Media,
        All,
        Parts,
        Alike,
    }

    /// What can be done with a title.
    #[qenum(MediaSpace)]
    enum Action {
        Open,
        Keep,
        Download,
        Finish,
        More,
    }

    /// The buttons that a key stands for, in the order of a controller's.
    #[qenum(MediaSpace)]
    enum Button {
        UpButton,
        DownButton,
        LeftButton,
        RightButton,
        ConfirmButton,
        BackButton,
        MenuButton,
        PreviousButton,
        NextButton,
    }

    // SAFETY: the declarations below are generated into C++ by cxx-qt and implemented
    // in Rust.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(Shown, shown)]
        // Nothing was told yet of what the player has.
        #[qproperty(bool, waiting)]
        // The sections of each page: their `heading`, and their `entries`. What a page
        // showed last stays while another is over it.
        #[qproperty(QList_QVariant, home)]
        #[qproperty(QList_QVariant, medium)]
        #[qproperty(QList_QVariant, title)]
        // The section and the entry that have the focus on each.
        #[qproperty(QPoint, home_focus)]
        #[qproperty(QPoint, medium_focus)]
        #[qproperty(QPoint, title_focus)]
        // The media that have a page, and the one whose page is open.
        #[qproperty(QList_QVariant, media)]
        #[qproperty(Medium, open_medium)]
        // The title of the page: its `name`, `facts`, `summary`, `cover` and `medium`.
        #[qproperty(QMap_QString_QVariant, about)]
        // How many columns the grid of the page has, which the view says.
        #[qproperty(i32, columns)]
        // What is printed on the buttons, a `Controller.ButtonLabels`, and whether the
        // right one confirms.
        #[qproperty(i32, button_labels)]
        #[qproperty(bool, confirms_right)]
        // What is held repeats: the view calls `tick()` at each frame.
        #[qproperty(bool, ticking)]
        type MediaSpace = super::MediaSpaceRust;

        /// The player asked to leave.
        #[qsignal]
        fn left(self: Pin<&mut MediaSpace>);

        /// A finger touched an entry.
        #[qinvokable]
        fn touch(self: Pin<&mut MediaSpace>, section: i32, entry: i32);
        /// A finger stayed on an entry.
        #[qinvokable]
        fn hold(self: Pin<&mut MediaSpace>, section: i32, entry: i32);
        /// A key of the keyboard went down or up.
        #[qinvokable]
        fn key(self: Pin<&mut MediaSpace>, button: Button, pressed: bool);
        #[qinvokable]
        fn tick(self: Pin<&mut MediaSpace>);
        #[qinvokable]
        fn go_to(self: Pin<&mut MediaSpace>, medium: Medium);
        #[qinvokable]
        fn go_back(self: Pin<&mut MediaSpace>);
    }

    impl cxx_qt::Threading for MediaSpace {}
}

pub use ffi::{MediaSpace, new_media_space};
