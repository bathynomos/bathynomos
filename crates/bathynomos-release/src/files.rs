//! The files of an update and of a release: their names, their compression, and the signed list
//! that consoles check.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::arch::Arch;
use crate::command::{run_command, spawn_error};

/// The identifier of the image that has no family, `ImageId=` in mkosi's configuration. The
/// names of its files start with it.
pub const IMAGE_ID: &str = "bathynomos";

/// Name of the files' list of hashes, and of its detached signature.
pub const CHECKSUMS: &str = "SHA256SUMS";
pub const SIGNATURE: &str = "SHA256SUMS.gpg";

/// The names of the files of a release for one processor. The image of a family is in no release
/// until its machines are tried (ADR 0069).
#[derive(Debug, PartialEq, Eq)]
pub struct ReleaseFiles {
    pub arch: Arch,
    pub kernel: String,
    pub hash_tree: String,
    pub system: String,
    pub medium: String,
}

impl ReleaseFiles {
    /// Finds them among `names`, which hold the identifiers of the partitions.
    pub fn find(names: &[String], version: &str, arch: Arch) -> Result<Self> {
        let only = |prefix: String, suffix: &str| {
            let mut matching = names
                .iter()
                .filter(|name| name.starts_with(&prefix) && name.ends_with(suffix));
            match (matching.next(), matching.next()) {
                (Some(name), None) => Ok(name.clone()),
                _ => bail!("there is not exactly one file {prefix}*{suffix}"),
            }
        };
        let system = format!("{IMAGE_ID}_{version}.usr-{}", arch.name());
        Ok(Self {
            arch,
            kernel: only(kernel_image(IMAGE_ID, version, arch), "")?,
            hash_tree: only(format!("{system}-verity."), ".raw.zst")?,
            system: only(format!("{system}."), ".raw.zst")?,
            medium: only(medium_name(version, arch), "")?,
        })
    }

    pub fn names(&self) -> [&str; 4] {
        [&self.kernel, &self.hash_tree, &self.system, &self.medium]
    }
}

/// The name of the installation medium of `version` for `arch`.
pub fn medium_name(version: &str, arch: Arch) -> String {
    format!("bathynomos-installer_{version}.{}.raw.zst", arch.name())
}

/// The name of the kernel image of `version` for `arch` in an update of `image`.
pub fn kernel_image(image: &str, version: &str, arch: Arch) -> String {
    format!("{image}_{version}.{}.efi", arch.name())
}

/// The names of the files in `dir`, sorted.
pub fn file_names(dir: &Path) -> Result<Vec<String>> {
    let mut names = fs::read_dir(dir)
        .and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .with_context(|| format!("failed to list {}", dir.display()))?;
    names.sort_unstable();
    Ok(names)
}

/// Compresses `file` into `compressed`, as systemd-sysupdate reads it.
pub fn compress(file: &Path, compressed: &Path) -> Result<()> {
    run_command(
        Command::new("zstd")
            .args(["--quiet", "--force", "-T0", "-10", "-o"])
            .arg(compressed)
            .arg(file),
    )
}

/// Writes the list of hashes of `files`, which are in `dir`, and signs it with the key in the
/// GnuPG directory `home`.
pub fn sign_list(dir: &Path, files: &[String], home: &Path) -> Result<()> {
    let checksums = Command::new("sha256sum")
        .args(files)
        .current_dir(dir)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|err| spawn_error("sha256sum", err))?;
    if !checksums.status.success() {
        bail!("`sha256sum` failed with {}", checksums.status);
    }
    fs::write(dir.join(CHECKSUMS), checksums.stdout)
        .with_context(|| format!("failed to write {CHECKSUMS}"))?;
    sign(&dir.join(CHECKSUMS), &dir.join(SIGNATURE), home)
}

/// Writes the detached signature of `file` by the key in the GnuPG directory `home`.
pub fn sign(file: &Path, signature: &Path, home: &Path) -> Result<()> {
    run_command(
        gpg(home)
            .args(["--detach-sign", "--output"])
            .arg(signature)
            .arg(file),
    )
}

/// GnuPG with its keys in `home`, without questions.
pub fn gpg(home: &Path) -> Command {
    let mut command = Command::new("gpg");
    command.args(["--batch", "--quiet", "--homedir"]).arg(home);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        [
            "bathynomos-installer_1.2.0.arm64.raw.zst",
            "bathynomos-installer_1.2.0.x86-64.raw.zst",
            "bathynomos_1.2.0.arm64.efi",
            "bathynomos_1.2.0.usr-arm64-verity.b1.raw.zst",
            "bathynomos_1.2.0.usr-arm64.b2.raw.zst",
            "bathynomos_1.2.0.usr-x86-64-verity.a1.raw.zst",
            "bathynomos_1.2.0.usr-x86-64.a2.raw.zst",
            "bathynomos_1.2.0.x86-64.efi",
        ]
        .map(str::to_owned)
        .into()
    }

    #[test]
    fn a_release_has_four_files_for_each_processor() -> Result<()> {
        let files = ReleaseFiles::find(&names(), "1.2.0", Arch::Arm64)?;
        assert_eq!(
            files.names(),
            [
                "bathynomos_1.2.0.arm64.efi",
                "bathynomos_1.2.0.usr-arm64-verity.b1.raw.zst",
                "bathynomos_1.2.0.usr-arm64.b2.raw.zst",
                "bathynomos-installer_1.2.0.arm64.raw.zst",
            ]
        );
        assert!(ReleaseFiles::find(&names(), "1.2.0", Arch::X86_64).is_ok());
        Ok(())
    }

    #[test]
    fn a_release_that_lacks_or_repeats_a_file_is_refused() {
        let mut repeated = names();
        repeated.push("bathynomos_1.2.0.usr-x86-64.a3.raw.zst".to_owned());
        assert!(ReleaseFiles::find(&repeated, "1.2.0", Arch::X86_64).is_err());
        assert!(ReleaseFiles::find(&names()[..7], "1.2.0", Arch::X86_64).is_err());
        assert!(ReleaseFiles::find(&names(), "1.2", Arch::X86_64).is_err());
    }

    #[test]
    fn a_release_takes_no_file_of_a_family() {
        let family: Vec<_> = names()
            .iter()
            .map(|name| name.replacen("bathynomos_", "bathynomos-family_", 1))
            .collect();
        assert!(ReleaseFiles::find(&family, "1.2.0", Arch::Arm64).is_err());
    }
}
