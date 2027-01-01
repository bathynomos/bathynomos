//! The knob of a toggle has the same room on every side, at the sizes of a phone.

mod common;

#[test]
fn the_knob_is_in_the_middle() {
    let failed = common::failed_checks("toggle.qml", include_str!("toggle.qml"));
    assert_eq!(failed, Some(0));
}
