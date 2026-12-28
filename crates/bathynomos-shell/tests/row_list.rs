//! A list of rows keeps to its stops when its size, its rows or its focus change.

mod common;

#[test]
fn a_list_keeps_to_its_stops() {
    let failed = common::failed_checks("row_list.qml", include_str!("row_list.qml"));
    assert_eq!(failed, Some(0));
}
