//! Builds the `BathynomOS.Media` QML module, and exports it to the programs that show
//! its pages.

use std::error::Error;

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() -> Result<(), Box<dyn Error>> {
    bathynomos_qt_build::forget_types_of_last_build("BathynomOS.Media")?;
    bathynomos_qt_build::compile_translations()?;
    let module = QmlModule::new("BathynomOS.Media")
        .depend("QtQuick")
        .depend("QtQuick.Shapes")
        .depend("BathynomOS.Design")
        .qml_file("qml/Artwork.qml")
        .qml_file("qml/BookContents.qml")
        .qml_file("qml/BookControls.qml")
        .qml_file("qml/BookEnd.qml")
        .qml_file("qml/BookView.qml")
        .qml_file("qml/BookText.qml")
        .qml_file("qml/CoverArt.qml")
        .qml_file("qml/EntryRow.qml")
        .qml_file("qml/Fade.qml")
        .qml_file("qml/HomePage.qml")
        .qml_file("qml/MediaTile.qml")
        .qml_file("qml/MediaView.qml")
        .qml_file("qml/MediumPage.qml")
        .qml_file("qml/MediumTile.qml")
        .qml_file("qml/PagePicture.qml")
        .qml_file("qml/PlayingBar.qml")
        .qml_file("qml/ProgressLine.qml")
        .qml_file("qml/SectionList.qml")
        .qml_file("qml/SeekBar.qml")
        .qml_file("qml/SmallPages.qml")
        .qml_file("qml/SoundView.qml")
        .qml_file("qml/SpreadPages.qml")
        .qml_file("qml/StripPages.qml")
        .qml_file("qml/TileRow.qml")
        .qml_file("qml/TitlePage.qml")
        .qml_file("qml/TitleWords.qml")
        .qml_file("qml/Waiting.qml")
        .qml_file(QmlFile::from("qml/Words.qml").singleton(true));
    CxxQtBuilder::new_qml_module(module)
        // Only the directory of the headers: cxx-qt-build watches it for changes, and
        // writes `.qmlls.ini` at the root, so the second build would start over.
        .crate_include_root(Some("cpp".to_owned()))
        .qt_module("Quick")
        .file("src/bridge.rs")
        .file("src/language.rs")
        .file("src/pictures.rs")
        .cpp_file("cpp/language.cpp")
        .cpp_file("cpp/pictures.cpp")
        .build()
        .export();
    println!("cargo:rerun-if-changed=qml");
    Ok(())
}
