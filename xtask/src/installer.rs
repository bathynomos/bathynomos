//! `cargo xtask installer`: makes the installation medium from the image, a disk image to
//! write to a USB drive (ADR 0028).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::{disk, repo_root};

/// The profile of the kernel image that the medium starts
/// (`image/mkosi.uki-profiles/installer.conf`).
const PROFILE: &str = "installer";

#[derive(clap::Args)]
pub struct Args {
    /// Disk image to install [default: out/image/prod/bathynomos.raw]
    #[arg(long, value_name = "PATH")]
    image: Option<PathBuf>,
    /// The boot loader of a single-board computer, made by image/arm64/single-board/build.sh,
    /// to put on the medium (ADR 0095)
    #[arg(long, value_name = "PATH")]
    boot_loader: Option<PathBuf>,
}

pub fn run(args: &Args) -> Result<()> {
    let root = repo_root();
    let image = args
        .image
        .clone()
        .unwrap_or_else(|| root.join("out/image/prod/bathynomos.raw"));
    let dir = root.join("out/installer");
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let medium = dir.join("bathynomos-installer.raw");
    make(&image, &medium)?;
    if let Some(loader) = &args.boot_loader {
        disk::write_boot_loader(&medium, loader)?;
    }
    println!("installation medium: {}", medium.display());
    Ok(())
}

/// Makes the installation medium, the file `medium`, from the disk image `image`.
pub fn make(image: &Path, medium: &Path) -> Result<()> {
    disk::copy_to_start(image, medium, PROFILE)
}
