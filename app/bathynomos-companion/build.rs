//! Builds the `BathynomOS.Companion` QML module.

use std::error::Error;
use std::fs;

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

/// A folder for each set of icons: each system has its own.
const ICONS: &str = "assets/icons";

/// The icon of the app.
const ICON: &str = "assets/app/bathynomos-companion";

fn main() -> Result<(), Box<dyn Error>> {
    bathynomos_qt_build::forget_types_of_last_build("BathynomOS.Companion")?;
    bathynomos_qt_build::compile_translations()?;
    let mut icons = Vec::new();
    for set in ["fluent", "material", "phosphor"] {
        for icon in fs::read_dir(format!("{ICONS}/{set}"))? {
            let icon = icon?.path();
            // Its licence is beside them.
            if icon.extension().is_some_and(|extension| extension == "svg") {
                icons.push(icon);
            }
        }
    }
    icons.sort();
    icons.push(format!("{ICON}.svg").into());
    let module = QmlModule::new("BathynomOS.Companion")
        .depend("QtQuick")
        .depend("QtQuick.Controls")
        .depend("QtQuick.Dialogs")
        .depend("QtQuick.Layouts")
        .qml_file(QmlFile::from("qml/Tokens.qml").singleton(true))
        .qml_file(QmlFile::from("qml/Look.qml").singleton(true))
        .qml_file(QmlFile::from("qml/Words.qml").singleton(true))
        .qml_file("qml/Main.qml")
        .qml_file("qml/PreparePage.qml")
        .qml_file("qml/EmptyView.qml")
        .qml_file("qml/GamesView.qml")
        .qml_file("qml/GameRow.qml")
        .qml_file("qml/GamePane.qml")
        .qml_file("qml/CoverPicture.qml")
        .qml_file("qml/CoverPage.qml")
        .qml_file("qml/WorkView.qml")
        .qml_file("qml/EndView.qml")
        .qml_file("qml/ProblemList.qml")
        .qml_file("qml/Card.qml")
        .qml_file("qml/TitleDialog.qml")
        .qml_file("qml/MissingDialog.qml")
        .qml_file("qml/SettingsPage.qml")
        .qml_file("qml/SettingRow.qml")
        .qml_file("qml/PluginRows.qml")
        .qml_file("qml/RemovalDialog.qml")
        .qml_file("qml/RepositoryCard.qml")
        .qml_file("qml/RepositoryDialog.qml")
        .qml_file("qml/ActionButton.qml")
        .qml_file("qml/Choice.qml")
        .qml_file("qml/Glyph.qml")
        .qml_file("qml/ListEntry.qml");
    CxxQtBuilder::new_qml_module(module)
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .qt_module("Svg")
        .crate_include_root(Some("cpp".to_owned()))
        .file("src/bridge.rs")
        .file("src/desktop.rs")
        .cpp_file("cpp/desktop.cpp")
        .qrc_resources(icons)
        .build();
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon(&format!("{ICON}.ico"))
        .set("ProductName", "BathynomOS")
        .set("FileDescription", "BathynomOS")
        .compile()?;
    println!("cargo:rerun-if-changed=qml");
    println!("cargo:rerun-if-changed=assets");
    Ok(())
}
