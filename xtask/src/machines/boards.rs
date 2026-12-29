//! The single-board computers whose boot loader BathynomOS builds: those of the machines covered
//! that U-Boot has a configuration for, on a processor that `image/arm64/single-board` knows
//! how to start (ADR 0095). Several machines may share a configuration, each with its own
//! device tree.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

use super::Machine;

/// The table that the boot loaders are built from.
pub const TABLE: &str = "image/arm64/single-board/boards";
const PROCESSORS: &str = "image/arm64/single-board/processors";

/// A board, and U-Boot's configuration for it.
#[derive(Debug, PartialEq, Eq)]
pub struct Board {
    pub model: String,
    /// Its identifier, which also names the file.
    pub name: String,
    processor: String,
    config: String,
    /// Linux's device tree for it.
    tree: String,
}

/// The identifiers of the processors that have a boot loader.
pub fn processors(root: &Path) -> Result<BTreeSet<String>> {
    let table = fs::read_to_string(root.join(PROCESSORS))
        .with_context(|| format!("cannot read {PROCESSORS}"))?;
    let rows = table.lines().filter(|line| !line.starts_with('#'));
    let processors = rows.filter_map(|row| row.split(' ').next());
    Ok(processors.map(str::to_owned).collect())
}

/// The boards among `machines`, by their name.
pub fn find<'a>(
    u_boot: &Path,
    processors: &BTreeSet<String>,
    machines: impl Iterator<Item = &'a Machine>,
) -> Result<Vec<Board>> {
    let configs = configs(u_boot)?;
    let mut boards = BTreeMap::new();
    for machine in machines.filter(|machine| processors.contains(&machine.processor)) {
        // U-Boot names its own device trees without a directory, and Linux's with it.
        let tree = &machine.tree;
        let names = [Some(tree.as_os_str()), tree.file_name()];
        let mut of_tree = names
            .iter()
            .flatten()
            .filter_map(|name| configs.get(name.to_str()?))
            .flatten();
        let Some(config) = of_tree.next() else {
            continue;
        };
        if let Some(other) = of_tree.next() {
            bail!("U-Boot has {config} and {other} for {}", tree.display());
        }
        let board = Board {
            name: machine.name.clone(),
            model: machine.model.clone(),
            processor: machine.processor.clone(),
            config: config.clone(),
            tree: tree.display().to_string(),
        };
        if boards.insert(machine.name.clone(), board).is_some() {
            bail!("two device trees are for {}", machine.name);
        }
    }
    ensure!(
        !boards.is_empty(),
        "U-Boot has no configuration for a board"
    );
    Ok(boards.into_values().collect())
}

/// U-Boot's configurations, by the device trees that each is for, but for those that do not
/// start from a disk or have no UEFI.
fn configs(u_boot: &Path) -> Result<BTreeMap<String, Vec<String>>> {
    let dir = u_boot.join("configs");
    let mut configs: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("cannot list {}", dir.display()))? {
        let path = entry?.path();
        let Some(name) = path
            .file_name()
            .and_then(|name| name.to_str()?.strip_suffix("_defconfig"))
        else {
            continue;
        };
        let config =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let value = |option: &str| {
            let mut lines = config.lines();
            let value = lines.find_map(|line| line.strip_prefix(option)?.strip_prefix('='));
            value.unwrap_or_default().trim_matches('"')
        };
        if config.lines().any(|line| {
            [
                "# CONFIG_SPL_MMC is not set",
                "# CONFIG_EFI_LOADER is not set",
            ]
            .contains(&line)
        }) {
            continue;
        }
        let trees: BTreeSet<_> = [value("CONFIG_DEFAULT_DEVICE_TREE"), value("CONFIG_OF_LIST")]
            .into_iter()
            .flat_map(str::split_whitespace)
            .collect();
        for tree in trees {
            configs
                .entry(tree.to_owned())
                .or_default()
                .push(name.to_owned());
        }
    }
    configs.values_mut().for_each(|names| names.sort_unstable());
    Ok(configs)
}

pub fn table(boards: &[Board]) -> String {
    let mut file = "\
# Written by `cargo xtask machines`: the boards that build.sh makes a boot loader for, by
# their identifier, with the processor, U-Boot's configuration and Linux's device tree.
"
    .to_owned();
    for board in boards {
        let _ = writeln!(
            file,
            "{} {} {} {}",
            board.name, board.processor, board.config, board.tree
        );
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(name: &str, tree: &str, processor: &str) -> Machine {
        Machine {
            model: name.to_uppercase(),
            tree: tree.into(),
            name: name.to_owned(),
            processor: processor.to_owned(),
            modules: BTreeSet::new(),
            missing: BTreeSet::new(),
            card: None,
            laptop: None,
        }
    }

    fn u_boot(configs: &[(&str, &str)]) -> Result<tempfile::TempDir> {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("configs"))?;
        for (name, text) in configs {
            fs::write(root.path().join("configs").join(name), text)?;
        }
        Ok(root)
    }

    const BOARD: &str = "CONFIG_ARM=y\nCONFIG_DEFAULT_DEVICE_TREE=\"maker/board\"\n";

    #[test]
    fn a_board_has_a_row_if_its_processor_and_a_configuration_are_known() -> Result<()> {
        let u_boot = u_boot(&[
            (
                "board-chip_defconfig",
                &format!("{BOARD}CONFIG_OF_LIST=\"maker/board maker/board-plus\"\n"),
            ),
            (
                "laptop_defconfig",
                "CONFIG_DEFAULT_DEVICE_TREE=\"maker/laptop\"\n# CONFIG_SPL_MMC is not set\n",
            ),
            (
                "console_defconfig",
                "CONFIG_DEFAULT_DEVICE_TREE=\"maker/console\"\n# CONFIG_EFI_LOADER is not set\n",
            ),
            (
                "tablet_defconfig",
                "CONFIG_DEFAULT_DEVICE_TREE=\"tablet\"\n",
            ),
            (
                "other_defconfig",
                "CONFIG_DEFAULT_DEVICE_TREE=\"maker/other\"\n",
            ),
            ("extra.config", BOARD),
        ])?;
        let machines = [
            machine("maker,tablet", "maker/tablet", "maker,chip"),
            machine("maker,board", "maker/board", "maker,chip"),
            machine("maker,board-plus", "maker/board-plus", "maker,chip"),
            machine("maker,console", "maker/console", "maker,chip"),
            machine("maker,laptop", "maker/laptop", "maker,chip"),
            machine("maker,unknown", "maker/unknown", "maker,chip"),
            machine("maker,other", "maker/other", "maker,other-chip"),
        ];
        let processors = BTreeSet::from(["maker,chip".to_owned()]);
        let boards = find(u_boot.path(), &processors, machines.iter())?;
        assert!(table(&boards).ends_with(
            "device tree.\n\
             maker,board maker,chip board-chip maker/board\n\
             maker,board-plus maker,chip board-chip maker/board-plus\n\
             maker,tablet maker,chip tablet maker/tablet\n"
        ));
        assert_eq!(boards.len(), 3);
        Ok(())
    }

    #[test]
    fn two_configurations_for_a_board_are_refused() -> Result<()> {
        let u_boot = u_boot(&[("a_defconfig", BOARD), ("b_defconfig", BOARD)])?;
        let machines = [machine("maker,board", "maker/board", "maker,chip")];
        let processors = BTreeSet::from(["maker,chip".to_owned()]);
        assert!(find(u_boot.path(), &processors, machines.iter()).is_err());
        Ok(())
    }
}
