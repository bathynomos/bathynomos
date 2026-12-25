//! `cargo xtask test-computer`: builds the player's computer of the scenario `computer` from
//! `tests/computer/`, with mkosi: a Linux with Sunshine and a test game.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::{cover, recreate_dir, repo_root, run_command, spawn_error};

const SOURCES: &str = "tests/computer";
const OUTPUT_DIR: &str = "out/computer";
/// Files made for the build, which stay out of its result.
const INPUTS_DIR: &str = "out/mkosi/computer";

/// The image of Sunshine 2026.1225.24740, which holds its package: the one that
/// `.github/workflows/tests.yml` installs.
const SUNSHINE: &str =
    "lizardbyte/sunshine@sha256:df5b67452a2aee530020c964eca1953cde99000562a4a92581b1fac77d92ce7e";
/// Where the image holds the package.
const PACKAGES: &str = "artifacts/";

#[derive(clap::Args)]
pub struct Args {
    /// Directory for mkosi's temporary files [default: mkosi's, /var/tmp].
    #[arg(long, value_name = "DIR")]
    workspace_dir: Option<PathBuf>,
}

pub fn run(args: &Args) -> Result<()> {
    let root = repo_root();
    let output = root.join(OUTPUT_DIR);
    let inputs = root.join(INPUTS_DIR);
    let packages = inputs.join("packages");
    let extra = inputs.join("extra");
    let programs = extra.join("etc/sunshine");
    recreate_dir(&inputs)?;
    for dir in [&packages, &programs]
        .into_iter()
        .chain(&args.workspace_dir)
    {
        fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))?;
    }
    get_sunshine(&inputs.join("image"), &packages)?;
    cover::write(&programs.join("cover.png"))?;

    recreate_dir(&output)?;
    let mut mkosi = Command::new("mkosi");
    mkosi
        .arg("--directory")
        .arg(root.join(SOURCES))
        .arg("--output-directory")
        .arg(&output)
        .arg("--package-directory")
        .arg(&packages)
        .arg("--extra-tree")
        .arg(&extra);
    if let Some(dir) = &args.workspace_dir {
        mkosi.arg("--workspace-directory").arg(dir);
    }
    run_command(mkosi.arg("build"))?;
    println!("computer: {}", output.display());
    Ok(())
}

/// The part of an image's manifest that names the archives of its files, in order.
#[derive(Deserialize)]
struct Manifest {
    layers: Vec<Layer>,
}

#[derive(Deserialize)]
struct Layer {
    digest: String,
}

/// Puts the package of Sunshine in `packages`, from its image, kept in `image`.
fn get_sunshine(image: &Path, packages: &Path) -> Result<()> {
    run_command(
        Command::new("skopeo")
            .args(["copy", "--quiet", "--override-os", "linux"])
            .args(["--override-arch", "amd64"])
            .arg(format!("docker://docker.io/{SUNSHINE}"))
            .arg(format!("dir:{}", image.display())),
    )?;
    let manifest: Manifest = serde_json::from_reader(File::open(image.join("manifest.json"))?)
        .context("invalid manifest of Sunshine's image")?;
    for layer in manifest.layers {
        let digest = layer.digest.strip_prefix("sha256:");
        let archive = image.join(digest.context("a layer is not named by its SHA-256")?);
        let Some(package) = find_package(&archive)? else {
            continue;
        };
        return run_command(
            Command::new("tar")
                .arg("--extract")
                .arg("--file")
                .arg(&archive)
                .arg("--directory")
                .arg(packages)
                .args(["--strip-components=1", "--", &package]),
        );
    }
    bail!("Sunshine's image holds no package");
}

/// The path of the package in a layer, if it is there.
fn find_package(archive: &Path) -> Result<Option<String>> {
    let listing = Command::new("tar")
        .arg("--list")
        .arg("--file")
        .arg(archive)
        .output()
        .map_err(|err| spawn_error("tar", err))?;
    ensure!(
        listing.status.success(),
        "failed to list {}",
        archive.display()
    );
    Ok(package_among(&String::from_utf8_lossy(&listing.stdout)))
}

fn package_among(listing: &str) -> Option<String> {
    listing
        .lines()
        .find(|path| path.starts_with(PACKAGES) && path.ends_with(".deb"))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_is_the_one_the_image_was_made_for() {
        assert_eq!(
            package_among("artifacts/\nartifacts/sunshine_1_amd64.deb\n").as_deref(),
            Some("artifacts/sunshine_1_amd64.deb")
        );
        assert_eq!(package_among("sunshine.deb\nusr/share/a.deb\n"), None);
    }
}
