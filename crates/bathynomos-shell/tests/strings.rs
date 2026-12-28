//! The strings built from names that the interface does not choose.

mod common;

#[test]
fn a_name_with_a_marker_stays_as_it_is() {
    let failed = common::failed_checks("strings.qml", include_str!("strings.qml"));
    assert_eq!(failed, Some(0));
}
