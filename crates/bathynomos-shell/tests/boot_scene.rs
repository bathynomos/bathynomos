//! The boot scene: the woodlouse comes and is the O of the name, the logo goes as the
//! console stops, and nothing more is drawn once it stands, is gone or is hidden.

mod common;

#[test]
fn the_woodlouse_comes_and_goes() {
    let failed = common::failed_checks("boot_scene.qml", include_str!("boot_scene.qml"));
    assert_eq!(failed, Some(0));
}
