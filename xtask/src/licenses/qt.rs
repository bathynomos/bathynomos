//! The licences of Qt and of what it holds, from the lists (SPDX) that come with its builds.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

use super::files::files_under;

/// The fields of a list that name the licences of a part.
const FIELDS: [&str; 2] = ["PackageLicenseConcluded: ", "PackageLicenseDeclared: "];

/// Writes in the folder `texts` of `directory` those of the licences that the lists of this
/// folder name. A list holds the texts that are not among the licences of SPDX.
pub fn install_texts(directory: &Path) -> Result<()> {
    let lists: Vec<_> = files_under(directory)?
        .into_iter()
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "spdx")
        })
        .collect();
    ensure!(
        !lists.is_empty(),
        "{} has no list of Qt",
        directory.display()
    );
    let output = directory.join("texts");
    fs::create_dir(&output).with_context(|| format!("failed to create {}", output.display()))?;
    for list in lists {
        let path = directory.join(list);
        let list = fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        for (name, text) in texts(&list).with_context(|| path.display().to_string())? {
            let path = output.join(name).with_added_extension("txt");
            fs::write(&path, text)
                .with_context(|| format!("failed to write {}", path.display()))?;
        }
    }
    Ok(())
}

/// The licences and the exceptions that `list` names, with their texts.
fn texts(list: &str) -> Result<Vec<(&str, &'static str)>> {
    let names: BTreeSet<&str> = list
        .lines()
        .filter_map(|line| FIELDS.iter().find_map(|field| line.strip_prefix(field)))
        .flat_map(|terms| terms.split([' ', '(', ')']))
        .filter(|name| !matches!(*name, "" | "AND" | "OR" | "WITH" | "NOASSERTION" | "NONE"))
        .collect();
    let own: BTreeSet<&str> = list
        .lines()
        .filter_map(|line| line.strip_prefix("LicenseID: "))
        .collect();
    let mut texts = Vec::new();
    for name in names {
        if let Some(license) = spdx::license_id(name) {
            texts.push((name, license.text()));
        } else if let Some(exception) = spdx::exception_id(name) {
            texts.push((name, exception.text()));
        } else if !own.contains(name) {
            bail!("{name} has no text");
        }
    }
    Ok(texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_licence_of_a_list_has_its_text() -> Result<()> {
        let list = "\
PackageName: Core
PackageLicenseConcluded: (LGPL-3.0-only OR LicenseRef-Shop) AND NOASSERTION
PackageLicenseDeclared: GPL-3.0-only WITH Qt-GPL-exception-1.0
LicenseID: LicenseRef-Shop
";
        let names: Vec<_> = texts(list)?.into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            ["GPL-3.0-only", "LGPL-3.0-only", "Qt-GPL-exception-1.0"]
        );
        Ok(())
    }

    #[test]
    fn a_list_made_on_windows_is_read() {
        let list = "PackageLicenseDeclared: LicenseRef-Shop\r\nLicenseID: LicenseRef-Shop\r\n";
        assert!(texts(list).is_ok_and(|texts| texts.is_empty()));
    }

    #[test]
    fn a_licence_without_a_text_is_refused() {
        let list = "PackageLicenseDeclared: LicenseRef-Unknown\n";
        assert!(texts(list).is_err());
    }
}
