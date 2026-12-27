//! `cargo xtask chromebook-fit`: describes to U-Boot's `mkimage` the image that the
//! firmware of a Chromebook starts, with one U-Boot for each family of processors
//! (`docs/adr/0097-one-partition-for-several-chromebooks.md`).
//!
//! `mkimage -f auto` gives every device tree the same kernel, so the description is
//! written here. Its form is the one that every generation of the firmware reads: no
//! device tree is compressed, and each configuration leaves its compatible strings to
//! its tree. It names no default: an unknown machine is refused by its firmware, and does
//! not start the U-Boot of another.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::machines::tree::Tree;

/// The size of the header of a kernel for 64-bit ARM, where it has its magic number, and
/// that number.
const HEADER_SIZE: usize = 64;
const MAGIC_OFFSET: usize = 56;
const MAGIC: &[u8] = b"ARM\x64";
/// Where the header has the offset of the kernel from a multiple of 2 MiB.
const TEXT_OFFSET: usize = 8;

/// The U-Boot of a family, in the directory of that family.
const KERNEL: &str = "u-boot-nodtb.bin";

#[derive(clap::Args)]
pub struct Args {
    /// A directory with one directory for each family, which holds its U-Boot,
    /// `u-boot-nodtb.bin`, and the device trees of its machines.
    #[arg(long, value_name = "DIR")]
    families: PathBuf,
    /// The description to write (`.its`).
    #[arg(long, value_name = "FILE")]
    output: PathBuf,
}

/// A device tree, and the U-Boot that starts with it.
struct Configuration {
    family: String,
    tree: PathBuf,
    compatible: Vec<String>,
}

pub fn run(args: &Args) -> Result<()> {
    let configurations = read(&args.families)?;
    check(&configurations)?;
    fs::write(&args.output, describe(&args.families, &configurations)?)
        .with_context(|| format!("failed to write {}", args.output.display()))
}

/// Every device tree under `families`, by family and then by name.
fn read(families: &Path) -> Result<Vec<Configuration>> {
    let mut configurations = Vec::new();
    for directory in entries(families)? {
        let family = name(&directory)?.to_owned();
        let kernel = directory.join(KERNEL);
        check_kernel(&read_file(&kernel)?)
            .with_context(|| format!("{} cannot start as a kernel", kernel.display()))?;
        let trees: Vec<_> = entries(&directory)?
            .into_iter()
            .filter(|path| path.extension().is_some_and(|extension| extension == "dtb"))
            .collect();
        ensure!(!trees.is_empty(), "{family} has no device tree");
        for tree in trees {
            let compatible = Tree::parse(&read_file(&tree)?)
                .with_context(|| format!("failed to read {}", tree.display()))?
                .compatible(0)
                .into_iter()
                .map(str::to_owned)
                .collect();
            configurations.push(Configuration {
                family: family.clone(),
                tree,
                compatible,
            });
        }
    }
    ensure!(!configurations.is_empty(), "no family was found");
    Ok(configurations)
}

/// The firmware reads the header of a kernel, and adds its offset to the address that it
/// has chosen: with another offset than 0, U-Boot would be out of the memory, or not
/// aligned as it needs to be.
fn check_kernel(kernel: &[u8]) -> Result<()> {
    let header = kernel
        .first_chunk::<HEADER_SIZE>()
        .context("it is shorter than the header of one")?;
    ensure!(
        header[MAGIC_OFFSET..].starts_with(MAGIC),
        "it does not have the header of one"
    );
    ensure!(
        header[TEXT_OFFSET..].starts_with(&0_u64.to_le_bytes()),
        "its header asks for an offset in memory"
    );
    Ok(())
}

/// The firmware takes a configuration by one compatible string of its tree. Which one, and
/// which tree when several have it, depends on its version: whatever it takes, the U-Boot
/// is the right one if no string is in the trees of two families.
fn check(configurations: &[Configuration]) -> Result<()> {
    let mut families = BTreeMap::new();
    for configuration in configurations {
        for compatible in &configuration.compatible {
            let family = *families.entry(compatible).or_insert(&configuration.family);
            ensure!(
                *family == configuration.family,
                "{compatible} is in the device trees of both {family} and {}",
                configuration.family
            );
        }
    }
    Ok(())
}

/// The source of the image, as `mkimage -f` reads it.
fn describe(families: &Path, configurations: &[Configuration]) -> Result<String> {
    let mut images = String::new();
    let mut choices = String::new();
    let mut last = None;
    for configuration in configurations {
        let Configuration { family, tree, .. } = configuration;
        if last != Some(family) {
            let kernel = fs::canonicalize(families.join(family).join(KERNEL))?;
            write!(
                images,
                r#"
		kernel-{family} {{
			description = "U-Boot for {family}";
			data = /incbin/("{}");
			type = "kernel";
			arch = "arm64";
			os = "linux";
			compression = "none";
			load = <0>;
			entry = <0>;
		}};"#,
                kernel.display()
            )?;
            last = Some(family);
        }
        let board = name(tree)?;
        write!(
            images,
            r#"
		fdt-{board} {{
			description = "{board}";
			data = /incbin/("{}");
			type = "flat_dt";
			arch = "arm64";
			compression = "none";
		}};"#,
            fs::canonicalize(tree)?.display()
        )?;
        write!(
            choices,
            r#"
		conf-{board} {{
			description = "{board}";
			kernel = "kernel-{family}";
			fdt = "fdt-{board}";
		}};"#
        )?;
    }
    Ok(format!(
        r#"/dts-v1/;

/ {{
	description = "U-Boot for Chromebooks";
	#address-cells = <1>;

	images {{{images}
	}};

	configurations {{{choices}
	}};
}};
"#
    ))
}

/// The files of a directory, sorted.
fn entries(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = fs::read_dir(directory)
        .and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.path()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .with_context(|| format!("failed to list {}", directory.display()))?;
    entries.sort();
    Ok(entries)
}

/// The name of a file without its extension.
fn name(path: &Path) -> Result<&str> {
    path.file_stem()
        .and_then(|name| name.to_str())
        .with_context(|| format!("{} has no usable name", path.display()))
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("failed to read {}", path.display()))
}

#[cfg(test)]
mod tests {
    use dtoolkit::model::{DeviceTree, DeviceTreeProperty};

    use super::*;

    /// The configurations that the firmware takes one of, as `src/boot/fit.c` of depthcharge
    /// does in the branch of each machine: it tries strings from the most to the least
    /// precise, and stops at the first that a tree has. Which of its trees it then takes
    /// depends on the branch.
    fn chosen<'a>(configurations: &'a [Configuration], tried: &[String]) -> Vec<&'a Configuration> {
        tried
            .iter()
            .map(|compatible| {
                configurations
                    .iter()
                    .filter(|configuration| configuration.compatible.contains(compatible))
                    .collect::<Vec<_>>()
            })
            .find(|configurations| !configurations.is_empty())
            .unwrap_or_default()
    }

    /// `firmware-gru-8785.B`, for Bob and Kevin: one string, or nothing.
    fn gru(board: &str, revision: u32) -> Vec<String> {
        vec![format!("google,{board}-rev{revision}")]
    }

    /// `firmware-scarlet-10388.B`.
    fn scarlet(revision: u32, sku: u32) -> Vec<String> {
        vec![
            format!("google,scarlet-rev{revision}-sku{sku}"),
            format!("google,scarlet-rev{revision}"),
            "google,scarlet".to_owned(),
        ]
    }

    /// `firmware-kukui-12573.B`.
    fn kukui(board: &str, revision: u32, sku: u32) -> Vec<String> {
        vec![
            format!("google,{board}-rev{revision}-sku{sku}"),
            format!("google,{board}-sku{sku}"),
            format!("google,{board}-rev{revision}"),
            format!("google,{board}"),
        ]
    }

    /// `firmware-trogdor-13577.B`.
    fn trogdor(board: &str, revision: u32, sku: u32) -> Vec<String> {
        vec![
            format!("google,{board}-rev{revision}-sku{sku}"),
            format!("google,{board}-rev{revision}"),
            format!("google,{board}-sku{sku}"),
            format!("google,{board}"),
        ]
    }

    /// The header of a kernel that asks for this offset.
    fn kernel(text_offset: u64) -> [u8; HEADER_SIZE] {
        let mut kernel = [0; HEADER_SIZE];
        kernel[TEXT_OFFSET..][..8].copy_from_slice(&text_offset.to_le_bytes());
        kernel[MAGIC_OFFSET..][..MAGIC.len()].copy_from_slice(MAGIC);
        kernel
    }

    #[test]
    fn a_kernel_that_the_firmware_would_misplace_is_refused() {
        assert!(check_kernel(&kernel(0)).is_ok());
        assert!(check_kernel(&kernel(0xffff_ffff_8000_0000)).is_err());
        assert!(check_kernel(&kernel(0)[..HEADER_SIZE - 1]).is_err());
        assert!(check_kernel(&[0; HEADER_SIZE]).is_err());
    }

    fn write_family(root: &Path, family: &str, trees: &[(&str, &[&str])]) -> Result<()> {
        let directory = root.join(family);
        fs::create_dir(&directory)?;
        fs::write(directory.join(KERNEL), kernel(0))?;
        for (name, compatible) in trees {
            let mut value = compatible.join("\0").into_bytes();
            value.push(0);
            let mut tree = DeviceTree::new();
            tree.find_node_mut("/")
                .context("no root")?
                .add_property(DeviceTreeProperty::new("compatible", value)?);
            fs::write(directory.join(format!("{name}.dtb")), tree.to_dtb())?;
        }
        Ok(())
    }

    /// Compatible strings of a few device trees of Linux.
    fn chromebooks() -> Result<(tempfile::TempDir, Vec<Configuration>)> {
        let root = tempfile::tempdir()?;
        write_family(
            root.path(),
            "rk3399",
            &[
                (
                    "rk3399-gru-bob",
                    &[
                        "google,bob-rev13",
                        "google,bob-rev4",
                        "google,bob",
                        "google,gru",
                        "rockchip,rk3399",
                    ],
                ),
                (
                    "rk3399-gru-kevin",
                    &[
                        "google,kevin-rev15",
                        "google,kevin-rev6",
                        "google,kevin",
                        "google,gru",
                        "rockchip,rk3399",
                    ],
                ),
                (
                    "rk3399-gru-scarlet-inx",
                    &[
                        "google,scarlet-rev15-sku6",
                        "google,scarlet-rev4-sku6",
                        "google,scarlet",
                        "google,gru",
                        "rockchip,rk3399",
                    ],
                ),
            ],
        )?;
        write_family(
            root.path(),
            "mt8183",
            &[
                (
                    "mt8183-kukui-krane-sku176",
                    &["google,krane-sku176", "google,krane", "mediatek,mt8183"],
                ),
                (
                    "mt8183-kukui-jacuzzi-juniper-sku16",
                    &["google,juniper-sku16", "google,juniper", "mediatek,mt8183"],
                ),
            ],
        )?;
        write_family(
            root.path(),
            "sc7180",
            &[
                ("sc7180-trogdor-lazor-r9", &["google,lazor", "qcom,sc7180"]),
                (
                    "sc7180-trogdor-lazor-r3-kb",
                    &["google,lazor-rev3-sku2", "qcom,sc7180"],
                ),
            ],
        )?;
        let configurations = read(root.path())?;
        Ok((root, configurations))
    }

    #[test]
    fn each_machine_gets_its_tree_and_the_u_boot_of_its_family() -> Result<()> {
        let (_root, configurations) = chromebooks()?;
        check(&configurations)?;
        for (tried, family, tree) in [
            (gru("bob", 4), "rk3399", "rk3399-gru-bob"),
            (gru("kevin", 6), "rk3399", "rk3399-gru-kevin"),
            (scarlet(4, 6), "rk3399", "rk3399-gru-scarlet-inx"),
            (
                kukui("krane", 3, 176),
                "mt8183",
                "mt8183-kukui-krane-sku176",
            ),
            (
                kukui("juniper", 1, 16),
                "mt8183",
                "mt8183-kukui-jacuzzi-juniper-sku16",
            ),
            (trogdor("lazor", 9, 0), "sc7180", "sc7180-trogdor-lazor-r9"),
            (
                trogdor("lazor", 3, 2),
                "sc7180",
                "sc7180-trogdor-lazor-r3-kb",
            ),
        ] {
            let [configuration] = chosen(&configurations, &tried)[..] else {
                panic!("not one configuration for {tried:?}");
            };
            assert_eq!(configuration.family, family);
            assert_eq!(name(&configuration.tree)?, tree);
        }
        assert!(chosen(&configurations, &trogdor("kingler", 1, 0)).is_empty());
        Ok(())
    }

    #[test]
    fn the_description_joins_each_tree_to_the_u_boot_of_its_family() -> Result<()> {
        let (root, configurations) = chromebooks()?;
        let description = describe(root.path(), &configurations)?;
        assert_eq!(description.matches("type = \"kernel\"").count(), 3);
        assert_eq!(description.matches("type = \"flat_dt\"").count(), 7);
        assert!(description.contains(
            "kernel = \"kernel-mt8183\";\n\t\t\tfdt = \"fdt-mt8183-kukui-krane-sku176\";"
        ));
        assert!(!description.contains("default"));
        Ok(())
    }

    #[test]
    fn a_string_in_two_families_is_refused() -> Result<()> {
        let root = tempfile::tempdir()?;
        write_family(root.path(), "one", &[("a", &["google,a", "google,common"])])?;
        write_family(root.path(), "two", &[("b", &["google,b", "google,common"])])?;
        assert!(check(&read(root.path())?).is_err());
        Ok(())
    }

    #[test]
    fn a_u_boot_without_the_header_of_a_kernel_is_refused() -> Result<()> {
        let root = tempfile::tempdir()?;
        write_family(root.path(), "one", &[("a", &["google,a"])])?;
        fs::write(root.path().join("one").join(KERNEL), [0; 128])?;
        assert!(read(root.path()).is_err());
        Ok(())
    }
}
