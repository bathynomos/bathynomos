//! The saves kept in `saves/`, written through the engines by the test games,
//! and that every later version of BathynomOS must read (`saves/README.md`).

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Whether the tests are asked to write the kept saves anew before reading
/// them.
pub fn writing() -> bool {
    std::env::var_os("BATHYNOMOS_WRITE_SAVES").is_some()
}

/// Keeps what is in `save_dir` as the save `name`. An archive holds what git
/// cannot: what an overlay writes to hide a file of the layer below, and the
/// attributes of a directory. The archive names no user and no date. A kept save
/// is not replaced: writing one anew starts by deleting it.
pub fn keep(name: &str, save_dir: &Path) -> io::Result<()> {
    if archive(name).exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("the save {name} is kept already"),
        ));
    }
    tar(
        &[
            "--create",
            "--gzip",
            "--format=posix",
            "--pax-option=delete=atime,delete=ctime",
            "--sort=name",
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "--mode=u+rw,go=rX",
            "--mtime=@0",
        ],
        name,
        save_dir,
        &["."],
    )
}

/// Puts the save `name` in the directory `save_dir`, as the engine left it.
pub fn restore(name: &str, save_dir: &Path) -> io::Result<()> {
    tar(&["--extract"], name, save_dir, &[])
}

fn tar(operation: &[&str], name: &str, directory: &Path, members: &[&str]) -> io::Result<()> {
    let status = Command::new("tar")
        .args(operation)
        .args(["--xattrs", "--xattrs-include=user.*", "--file"])
        .arg(archive(name))
        .arg("--directory")
        .arg(directory)
        .args(members)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "tar failed on the save {name}: {status}"
        )))
    }
}

fn archive(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("saves")
        .join(format!("{name}.tar.gz"))
}
