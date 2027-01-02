//! What a page declares outlives a collection of garbage that starts as it is made.
//! Qt 6.12.1 loses it without the patch of `image/qt`.

mod common;

#[test]
fn a_page_keeps_its_properties() {
    let failed = common::failed_checks("garbage.qml", include_str!("garbage.qml"));
    assert_eq!(failed, Some(0));
}
