//! Where the shell finds engines, the player's data, the catalog and the
//! pictures of profiles, and keeps settings.

use std::path::{Path, PathBuf};

/// Catalog files installed by the image (ADR 0018).
pub const CATALOG_DIR: &str = "/usr/share/hearth/catalog";
/// Pictures of profiles installed by the image (`hearth_design::avatars`).
pub const AVATARS_DIR: &str = "/usr/share/hearth/avatars";

/// The list of Hearth's own apps installed by the image, with its keys (ADR 0052).
pub const HEARTH_APPS_DIR: &str = "/usr/share/hearth/apps";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The player's data, which `hearth-library` lays out, and which game
    /// units see only their own part of.
    pub data: PathBuf,
    /// Engine manifests (`protocols/engine-manifest.md`).
    pub engines: PathBuf,
    /// Catalog files that name games by their hash.
    pub catalog: PathBuf,
    /// The program that reads discs for the library.
    pub disc_reader: PathBuf,
    /// The list of Hearth's own apps that the image has.
    pub hearth_apps: PathBuf,
    /// The files of the pictures that profiles have.
    pub avatars: PathBuf,
    /// The console-wide settings the player changed.
    pub settings: PathBuf,
    /// The update of the system applied last.
    pub update: PathBuf,
    /// The record of the first boot.
    pub first_boot: PathBuf,
    /// The copies of saves that the open app has, which no restart of the console keeps.
    pub lent_saves: PathBuf,
}

impl Paths {
    /// Paths of an installed system: engines, catalog, reader of discs,
    /// Hearth's own apps and pictures from the image, player data under `data`, normally
    /// `/var/lib/hearth`, and what lasts as long as the session under `runtime`.
    pub fn new(
        engines: PathBuf,
        catalog: PathBuf,
        disc_reader: PathBuf,
        hearth_apps: PathBuf,
        avatars: PathBuf,
        data: &Path,
        runtime: &Path,
    ) -> Self {
        Self {
            data: data.to_owned(),
            engines,
            catalog,
            disc_reader,
            hearth_apps,
            avatars,
            settings: data.join("settings.toml"),
            update: data.join("update.toml"),
            first_boot: data.join("first-boot.toml"),
            lent_saves: runtime.join("hearth-lent"),
        }
    }
}
