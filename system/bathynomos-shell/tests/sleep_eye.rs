//! The eye around a sleep: it shuts, opens, and shows shut at once
//! to a console that may be suspended at once.

mod common;

#[test]
fn the_eye_shuts_and_opens() {
    let failed = common::failed_checks("sleep_eye.qml", include_str!("sleep_eye.qml"));
    assert_eq!(failed, Some(0));
}
