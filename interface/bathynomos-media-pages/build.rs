//! Builds the `BathynomOS.Media` QML module, and exports it to the programs that show
//! its pages.

use std::error::Error;

use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() -> Result<(), Box<dyn Error>> {
    bathynomos_qt_build::forget_types_of_last_build("BathynomOS.Media")?;
    let module = QmlModule::new("BathynomOS.Media")
        .depend("QtQuick")
        .depend("QtQuick.Shapes")
        .depend("BathynomOS.Design")
        .qml_file("qml/Artwork.qml")
        .qml_file("qml/CoverArt.qml")
        .qml_file("qml/EntryRow.qml")
        .qml_file("qml/Fade.qml")
        .qml_file("qml/HomePage.qml")
        .qml_file("qml/MediaTile.qml")
        .qml_file("qml/MediumPage.qml")
        .qml_file("qml/MediumTile.qml")
        .qml_file("qml/ProgressLine.qml")
        .qml_file("qml/SectionList.qml")
        .qml_file("qml/TileRow.qml")
        .qml_file("qml/TitlePage.qml")
        .qml_file("qml/TitleWords.qml");
    CxxQtBuilder::new_qml_module(module)
        .qt_module("Quick")
        .build()
        .export();
    println!("cargo:rerun-if-changed=qml");
    Ok(())
}
