//! Builds the `BathynomOS.App` QML module.

use std::error::Error;

use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() -> Result<(), Box<dyn Error>> {
    bathynomos_qt_build::forget_types_of_last_build("BathynomOS.App")?;
    let module = QmlModule::new("BathynomOS.App")
        .depend("QtQuick")
        .depend("BathynomOS.Design")
        .depend("BathynomOS.Media")
        .qml_file("qml/Main.qml");
    CxxQtBuilder::new_qml_module(module)
        .qt_module("Quick")
        .qrc_resources(["assets/manrope/Manrope.ttf"])
        .build();
    println!("cargo:rerun-if-changed=qml");
    Ok(())
}
