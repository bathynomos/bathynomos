//! The `SelfTestController` QObject, implemented in `crate::controller`.

use crate::controller::SelfTestControllerRust;

#[cxx_qt::bridge(namespace = "bathynomos")]
pub mod ffi {
    // SAFETY: the enums of the bridge of bathynomos-design, declared with its
    // header.
    #[namespace = "bathynomos::Controller"]
    unsafe extern "C++" {
        include!("bathynomos-design/src/bridge.cxxqt.h");
        type ButtonLabels = bathynomos_design::bridge::ButtonLabels;
        type ControllerButton = bathynomos_design::bridge::ControllerButton;
        type Direction = bathynomos_design::bridge::Direction;
    }

    // SAFETY: the types of cxx-qt-lib, declared with their headers.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qlist.h");
        #[namespace = ""]
        type QList_u32 = cxx_qt_lib::QList<u32>;
        include!("cxx-qt-lib/qstringlist.h");
        #[namespace = ""]
        type QStringList = cxx_qt_lib::QStringList;
    }

    // SAFETY: the types of bathynomos-shell-client, declared with its headers.
    unsafe extern "C++" {
        include!("bathynomos-shell-client/shell_client.h");
        type Axis = bathynomos_shell_client::Axis;
        type Button = bathynomos_shell_client::Button;
        type ShellClient = bathynomos_shell_client::ShellClient;
    }

    // SAFETY: defined in cpp/controller_factory.cpp with this signature; it only
    // constructs the object.
    unsafe extern "C++" {
        include!("bathynomos-self-test/controller_factory.h");
        #[rust_name = "new_self_test_controller"]
        fn newSelfTestController(setup: SelfTestSetup) -> UniquePtr<SelfTestController>;
    }

    /// The state that a new `SelfTestController` takes over.
    struct SelfTestSetup {
        state: Box<SelfTestControllerRust>,
    }

    // Reached in QML as `SelfTest.<value>`.
    #[qml_element]
    qnamespace!("bathynomos::SelfTest");

    /// `crate::state::Scene`.
    #[qenum]
    #[namespace = "bathynomos::SelfTest"]
    enum Screen {
        Welcome,
        Picture,
        Sound,
        Vibration,
        Touch,
        NoController,
        PressControl,
        TurnStick,
        Sleep,
        Asleep,
        Awake,
        End,
        Leaving,
    }

    // SAFETY: the declarations below are generated into C++ by cxx-qt and
    // implemented in Rust.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[base = ShellClient]
        #[qproperty(Screen, screen)]
        // The place of the focused answer to a question.
        #[qproperty(i32, answer)]
        // The button to press.
        #[qproperty(ControllerButton, control)]
        // Whether the stick to turn is the right one.
        #[qproperty(bool, right_stick)]
        #[qproperty(bool, any_connected)]
        // Whether the control is asked for again, since the answer was another one.
        #[qproperty(bool, again)]
        // How many controls, sounds or corners were asked for, this one included, and
        // how many there are.
        #[qproperty(i32, step)]
        #[qproperty(i32, steps)]
        // The middle of the circle to touch, in fractions of the window's width
        // and height.
        #[qproperty(f64, mark_x)]
        #[qproperty(f64, mark_y)]
        // The seconds until the tests go on by themselves.
        #[qproperty(i32, seconds_left)]
        // The tests that did not pass, at the end.
        #[qproperty(i32, not_passed)]
        // What the hints show, and what is printed on the controller.
        #[qproperty(ButtonLabels, button_labels)]
        #[qproperty(ButtonLabels, printed_labels)]
        #[qproperty(bool, confirms_right)]
        type SelfTestController = super::SelfTestControllerRust;

        /// A finger landed there, in fractions of the window's width and height.
        #[qinvokable]
        fn touched(self: Pin<&mut SelfTestController>, x: f64, y: f64);

        /// `Effect::Press`.
        #[qsignal]
        fn element_pressed(self: Pin<&mut SelfTestController>);
        /// `Effect::Boundary`.
        #[qsignal]
        fn boundary_reached(self: Pin<&mut SelfTestController>, direction: Direction);

        #[inherit]
        #[qsignal]
        fn show_requested(self: Pin<&mut SelfTestController>);
        #[inherit]
        #[qsignal]
        fn input_requested(self: Pin<&mut SelfTestController>, controller: u32);
        #[inherit]
        #[qsignal]
        fn input_not_needed(self: Pin<&mut SelfTestController>);
        #[inherit]
        #[qsignal]
        fn vibration_requested(self: Pin<&mut SelfTestController>, controller: u32);
        #[inherit]
        #[qsignal]
        fn leave_requested(self: Pin<&mut SelfTestController>);

        #[cxx_override]
        fn press(self: Pin<&mut SelfTestController>, button: Button, controller: i64);
        #[cxx_override]
        fn foreground(self: Pin<&mut SelfTestController>, game: bool);
        #[cxx_override]
        fn hints(self: Pin<&mut SelfTestController>, labels: ButtonLabels, confirms_right: bool);
        #[cxx_override]
        fn printed(self: Pin<&mut SelfTestController>, labels: ButtonLabels);
        #[cxx_override]
        fn drawn(self: Pin<&mut SelfTestController>);
        #[cxx_override]
        fn controllers(
            self: Pin<&mut SelfTestController>,
            ids: &QList_u32,
            names: &QStringList,
            vibrating: &QList_u32,
        );
        #[cxx_override]
        fn primary_touch(self: Pin<&mut SelfTestController>, present: bool);
        #[cxx_override]
        fn input_started(self: Pin<&mut SelfTestController>);
        #[cxx_override]
        fn raw_press(self: Pin<&mut SelfTestController>, button: ControllerButton);
        #[cxx_override]
        fn raw_axis(self: Pin<&mut SelfTestController>, axis: Axis, value: f64);
    }

    impl cxx_qt::Threading for SelfTestController {}
    impl cxx_qt::Constructor<(SelfTestSetup,), NewArguments = (SelfTestSetup,)> for SelfTestController {}
    impl UniquePtr<SelfTestController> {}
}

pub use ffi::{Screen, SelfTestController, SelfTestSetup, new_self_test_controller};
