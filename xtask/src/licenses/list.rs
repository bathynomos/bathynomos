//! The list of the components of an image, from the packages it has installed, the crates its
//! programs link, the recipes of the cores and `image/licenses/components.toml`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use bathynomos_components::{Component, OWN_LICENSE};
use serde::Deserialize;
use spdx::{Expression, ParseMode};

use super::LICENSES_DIR;
use super::crates;
use super::files::files_under;
use super::html;
use crate::cores;
use crate::pacman::Entry;

/// The packages installed in the image, which mkosi forgets once it is built.
const PACKAGES: &str = "var/lib/pacman/local";

/// The package whose files are the texts of the common licences, for the others.
const COMMON: &str = "licenses";

/// `image/licenses/components.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    component: Vec<ListedComponent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListedComponent {
    name: String,
    /// In [`LICENSES_DIR`].
    directory: PathBuf,
    license: Option<String>,
}

/// A component that is neither a package nor a crate.
pub struct Other {
    name: String,
    pub directory: PathBuf,
    licenses: Vec<String>,
}

/// Those that the repository at `root` describes. Fails for a core that is not among them, and
/// for one without a licence that is not a core.
pub fn others(root: &Path) -> Result<Vec<Other>> {
    let path = root.join("image/licenses/components.toml");
    let text =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let Listed { component } = toml::from_str(&text).with_context(|| path.display().to_string())?;
    let recipes = cores::all(root)?
        .into_iter()
        .map(|core| {
            (
                PathBuf::from(core.component.name),
                core.component.recipe.license,
            )
        })
        .collect();
    resolve(component, recipes).with_context(|| path.display().to_string())
}

/// `listed`, with the licences of the cores from their `recipes`.
fn resolve(
    listed: Vec<ListedComponent>,
    mut recipes: BTreeMap<PathBuf, String>,
) -> Result<Vec<Other>> {
    let mut others = Vec::new();
    for component in listed {
        let license = match (component.license, recipes.remove(&component.directory)) {
            (Some(license), None) | (None, Some(license)) => license,
            (Some(_), Some(_)) => bail!("the recipe of {} has its licence", component.name),
            (None, None) => bail!("{} has no licence", component.name),
        };
        others.push(Other {
            licenses: terms(&license).with_context(|| component.name.clone())?,
            name: component.name,
            directory: component.directory,
        });
    }
    ensure!(
        recipes.is_empty(),
        "these cores are missing: {:?}",
        recipes.keys()
    );
    Ok(others)
}

/// The components of the image whose tree is `root`. Fails for one without a text, and for a
/// text that belongs to none. Pages in HTML are replaced by their text, and the descriptions of
/// the crates, which are in the list then, are removed.
pub fn components(root: &Path, others: &[Other]) -> Result<Vec<Component>> {
    let licenses = root.join(LICENSES_DIR);
    let (mut components, mut listed, mut problems) = packages(root)?;
    let crates = crates::take_installed(&licenses)?;
    listed.extend(crates.iter().flat_map(|krate| krate.texts.clone()));
    components.extend(crates);
    let mut components = by_name(components);
    let without_text = components
        .iter()
        .filter(|component| component.texts.is_empty())
        .map(|component| format!("{} has no licence text", component.name));
    problems.extend(without_text);

    let mut texts: BTreeMap<&Path, Vec<PathBuf>> = BTreeMap::new();
    for file in files_under(&licenses)? {
        if listed.contains(&file) {
            continue;
        }
        let owner = others
            .iter()
            .map(|other| other.directory.as_path())
            .filter(|directory| file.starts_with(directory))
            .max_by_key(|directory| directory.components().count());
        match owner {
            Some(owner) => {
                let text = without_html(&licenses, file)?;
                texts.entry(owner).or_default().push(text);
            }
            None => problems.push(format!("{} belongs to no component", file.display())),
        }
    }
    ensure!(problems.is_empty(), "{}", problems.join("\n"));
    for other in others {
        // The directory of another image otherwise.
        if let Some(texts) = texts.remove(other.directory.as_path()) {
            components.push(Component {
                name: other.name.clone(),
                licenses: other.licenses.clone(),
                texts,
            });
        }
    }
    Ok(components)
}

/// The packages installed in `root`, each under the name of what it was built from, and every
/// file they have in [`LICENSES_DIR`]. Last, what is wrong with these files.
fn packages(root: &Path) -> Result<(Vec<Component>, BTreeSet<PathBuf>, Vec<String>)> {
    let licenses = root.join(LICENSES_DIR);
    let database = root.join(PACKAGES);
    let mut components = Vec::new();
    let mut files = BTreeSet::new();
    let mut problems = Vec::new();
    for directory in entries(&database)? {
        if !directory.is_dir() {
            continue;
        }
        let read = |name| {
            let file = directory.join(name);
            fs::read_to_string(&file).with_context(|| format!("failed to read {}", file.display()))
        };
        let (description, installed) = (read("desc")?, read("files")?);
        let entry = Entry::parse(&description);
        let mut texts = Vec::new();
        for file in Entry::parse(&installed).values("FILES") {
            // A name that ends with a slash is a directory, whose files have their own lines.
            if file.starts_with(LICENSES_DIR) && !file.ends_with('/') {
                match behind(root, Path::new(file))? {
                    found if found.is_empty() => problems.push(format!("{file} is missing")),
                    found => texts.extend(found),
                }
            }
        }
        files.extend(texts.iter().cloned());
        if entry.value("NAME")? == COMMON {
            continue;
        }

        let mut names = Vec::new();
        for license in entry.values("LICENSE") {
            names.extend(terms_of_package(license));
        }
        for name in &names {
            let common = common_texts(name).filter(|text| licenses.join(text).is_file());
            texts.extend(common);
        }
        components.push(Component {
            name: entry.base()?.to_owned(),
            licenses: names,
            texts,
        });
    }
    Ok((components, files, problems))
}

/// What `directory` holds, in an order that does not change from one build to the next.
pub fn entries(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = fs::read_dir(directory)
        .and_then(|entries| {
            entries
                .map(|entry| Ok(entry?.path()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .with_context(|| format!("failed to read {}", directory.display()))?;
    entries.sort();
    Ok(entries)
}

/// `components` with those of one name in one, such as the packages built from the same sources,
/// the versions of a crate, and a library with the crate that calls it.
fn by_name(components: Vec<Component>) -> Vec<Component> {
    let mut merged: BTreeMap<String, Component> = BTreeMap::new();
    for component in components {
        let into = merged
            .entry(component.name.clone())
            .or_insert_with(|| Component {
                name: component.name,
                licenses: Vec::new(),
                texts: Vec::new(),
            });
        add_new(&mut into.licenses, component.licenses);
        add_new(&mut into.texts, component.texts);
    }
    merged.into_values().collect()
}

fn add_new<T: PartialEq>(to: &mut Vec<T>, items: Vec<T>) {
    for item in items {
        if !to.contains(&item) {
            to.push(item);
        }
    }
}

/// The files at `path` of the tree `root`, relative to [`LICENSES_DIR`]: none when it is
/// missing. A package can have a link there, to the directory of another or to a text among
/// its documentation, which keeps the name of the link.
fn behind(root: &Path, path: &Path) -> Result<Vec<PathBuf>> {
    let mut within = path.strip_prefix(LICENSES_DIR)?.to_owned();
    let mut path = path.to_owned();
    while root.join(&path).is_symlink() {
        let target = fs::read_link(root.join(&path))?;
        path = match target.strip_prefix("/") {
            Ok(target) => target.to_owned(),
            Err(_) => from_beside(&path, &target),
        };
        if let Ok(relative) = path.strip_prefix(LICENSES_DIR) {
            within = relative.to_owned();
        }
    }
    let target = root.join(&path);
    if target.is_file() {
        return Ok(vec![within]);
    }
    if !target.is_dir() {
        return Ok(Vec::new());
    }
    let files = files_under(&target)?;
    Ok(files.into_iter().map(|file| within.join(file)).collect())
}

/// Where the relative `target` of the link `path` leads.
fn from_beside(path: &Path, target: &Path) -> PathBuf {
    let mut to = path.to_owned();
    to.pop();
    for part in target {
        if part == ".." {
            to.pop();
        } else {
            to.push(part);
        }
    }
    to
}

/// Replaces the page `file` of `licenses` by its text, unless it is one already.
fn without_html(licenses: &Path, file: PathBuf) -> Result<PathBuf> {
    if file
        .extension()
        .is_none_or(|extension| extension != "html" && extension != "htm")
    {
        return Ok(file);
    }
    let page = licenses.join(&file);
    let html =
        fs::read_to_string(&page).with_context(|| format!("failed to read {}", page.display()))?;
    let text = html::to_text(&html).with_context(|| page.display().to_string())?;
    let file = file.with_extension("txt");
    ensure!(
        !licenses.join(&file).exists(),
        "{} has a page of the same name",
        file.display()
    );
    fs::write(licenses.join(&file), text)?;
    fs::remove_file(page)?;
    Ok(file)
}

/// The texts of the licences and exceptions that `term` names, as the package [`COMMON`] has
/// them.
fn common_texts(term: &str) -> impl Iterator<Item = PathBuf> {
    term.split([' ', '(', ')'])
        .filter(|name| !name.is_empty())
        .map(|name| PathBuf::from(format!("spdx/{name}.txt")))
}

/// The parts of an SPDX expression that all apply: `MIT AND (ISC OR 0BSD)` has two.
pub fn terms(expression: &str) -> Result<Vec<String>> {
    // Some crates still have `GPL-3.0`.
    let mode = ParseMode {
        allow_deprecated: true,
        ..ParseMode::STRICT
    };
    Expression::parse_mode(expression, mode)
        .map_err(|error| anyhow::anyhow!("invalid SPDX expression {expression:?}: {error}"))?;
    let mut depth = 0;
    let mut terms = vec![Vec::new()];
    for word in expression.split_whitespace() {
        match word {
            // It binds less than AND: the expression is a single choice.
            "OR" if depth == 0 => return Ok(vec![expression.to_owned()]),
            "AND" if depth == 0 => terms.push(Vec::new()),
            _ => {
                depth += word.matches('(').count();
                depth -= word.matches(')').count();
                if let Some(term) = terms.last_mut() {
                    term.push(word);
                }
            }
        }
    }
    Ok(terms
        .into_iter()
        .map(|words| {
            let term = words.join(" ");
            match term
                .strip_prefix('(')
                .and_then(|term| term.strip_suffix(')'))
            {
                Some(inside) if !inside.contains(['(', ')']) => inside.to_owned(),
                _ => term,
            }
        })
        .collect())
}

/// The same for what a package of the distribution declares, which can be older than SPDX's
/// names.
fn terms_of_package(license: &str) -> Vec<String> {
    let license = match license {
        "GPL" => "GPL-2.0-or-later",
        "GPL2" => "GPL-2.0-only",
        "GPL3" => "GPL-3.0-or-later",
        "LGPL" | "LGPL2.1" => "LGPL-2.1-or-later",
        "LGPL3" => "LGPL-3.0-or-later",
        license => license,
    };
    terms(license).unwrap_or_else(|_| {
        let name = license.trim_start_matches("custom:");
        let name = name.replace(
            |character: char| !character.is_ascii_alphanumeric() && character != '.',
            "-",
        );
        vec![format!("{OWN_LICENSE}{name}")]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, file: &str, text: &str) -> Result<()> {
        let path = root.join(file);
        fs::create_dir_all(path.parent().context("no parent")?)?;
        Ok(fs::write(path, text)?)
    }

    fn package(root: &Path, name: &str, base: &str, license: &str, files: &[&str]) -> Result<()> {
        write(
            root,
            &format!("{PACKAGES}/{name}-1/desc"),
            &format!("%NAME%\n{name}\n\n%BASE%\n{base}\n\n%LICENSE%\n{license}\n"),
        )?;
        write(
            root,
            &format!("{PACKAGES}/{name}-1/files"),
            &format!("%FILES%\nusr/share/licenses/\n{}\n", files.join("\n")),
        )
    }

    fn component(name: &str, licenses: &[&str], texts: &[&str]) -> Component {
        Component {
            name: name.to_owned(),
            licenses: licenses
                .iter()
                .map(|license| (*license).to_owned())
                .collect(),
            texts: texts.iter().map(PathBuf::from).collect(),
        }
    }

    fn other(name: &str, directory: &str) -> Other {
        Other {
            name: name.to_owned(),
            directory: directory.into(),
            licenses: vec!["MIT".to_owned()],
        }
    }

    /// An image with packages, a crate and an engine.
    fn image() -> Result<tempfile::TempDir> {
        let image = tempfile::tempdir()?;
        let root = image.path();
        let licenses = root.join(LICENSES_DIR);
        for text in [
            "spdx/GPL-2.0-only.txt",
            "mesa/LICENSE",
            "engine/LICENSE",
            "engine/parts/wine/COPYING",
            "crates/anyhow-1/LICENSE",
        ] {
            write(&licenses, text, "A text")?;
        }
        write(&licenses, "engine/notices.html", "<p>A &amp; B</p>")?;
        std::os::unix::fs::symlink("mesa", licenses.join("mesa-drivers"))?;
        let common = ["usr/share/licenses/spdx/GPL-2.0-only.txt"];
        package(root, "licenses", "licenses", "0BSD", &common)?;
        package(root, "linux", "linux", "GPL-2.0-only", &[])?;
        let own = ["usr/share/licenses/mesa/LICENSE"];
        package(root, "mesa", "mesa", "MIT", &own)?;
        let documented = "usr/share/doc/mesa-drivers/NOTICE";
        write(root, documented, "A text")?;
        std::os::unix::fs::symlink(format!("/{documented}"), licenses.join("mesa/NOTICE"))?;
        let relative = "../../doc/mesa-drivers/NOTICE";
        std::os::unix::fs::symlink(relative, licenses.join("mesa/COPYING"))?;
        let link = [
            "usr/share/licenses/mesa-drivers",
            "usr/share/licenses/mesa/NOTICE",
            "usr/share/licenses/mesa/COPYING",
        ];
        package(root, "mesa-drivers", "mesa", "GPL2", &link)?;
        write(root, &format!("{PACKAGES}/ALPM_DB_VERSION"), "9")?;
        let anyhow = component("anyhow", &["MIT"], &["crates/anyhow-1/LICENSE"]);
        bathynomos_components::write(vec![anyhow], &licenses.join("crates/bathynomos.json"))?;
        Ok(image)
    }

    #[test]
    fn every_part_of_an_image_is_listed_with_its_texts() -> Result<()> {
        let image = image()?;
        let others = [
            other("Engine", "engine"),
            other("Wine", "engine/parts/wine"),
            other("Another image's", "firmware"),
        ];
        let mut listed = components(image.path(), &others)?;
        for component in &mut listed {
            component.texts.sort();
        }
        assert_eq!(
            listed,
            [
                component("anyhow", &["MIT"], &["crates/anyhow-1/LICENSE"]),
                component("linux", &["GPL-2.0-only"], &["spdx/GPL-2.0-only.txt"]),
                component(
                    "mesa",
                    &["MIT", "GPL-2.0-only"],
                    &[
                        "mesa/COPYING",
                        "mesa/LICENSE",
                        "mesa/NOTICE",
                        "spdx/GPL-2.0-only.txt"
                    ]
                ),
                component(
                    "Engine",
                    &["MIT"],
                    &["engine/LICENSE", "engine/notices.txt"]
                ),
                component("Wine", &["MIT"], &["engine/parts/wine/COPYING"]),
            ]
        );
        let page = image.path().join(LICENSES_DIR).join("engine/notices.txt");
        assert_eq!(fs::read_to_string(page)?, "A & B\n");
        Ok(())
    }

    #[test]
    fn everything_that_is_wrong_is_told_at_once() -> Result<()> {
        let image = image()?;
        package(image.path(), "bare", "bare", "Zlib", &[])?;
        fs::remove_dir_all(image.path().join("usr/share/doc"))?;
        let problems = components(image.path(), &[other("Wine", "engine/parts/wine")])
            .err()
            .context("the image is accepted")?
            .to_string();
        assert_eq!(
            problems,
            "usr/share/licenses/mesa/NOTICE is missing\n\
             usr/share/licenses/mesa/COPYING is missing\n\
             bare has no licence text\n\
             engine/LICENSE belongs to no component\n\
             engine/notices.html belongs to no component"
        );
        Ok(())
    }

    #[test]
    fn a_core_has_the_licence_of_its_recipe() -> Result<()> {
        let listed = |name: &str, license: Option<&str>| ListedComponent {
            name: name.to_owned(),
            directory: name.to_lowercase().into(),
            license: license.map(str::to_owned),
        };
        let recipes = || BTreeMap::from([("mesen".into(), "GPL-3.0-only".to_owned())]);
        let both = vec![listed("Mesen", None), listed("Wine", Some("MIT AND Zlib"))];
        let licenses: Vec<_> = resolve(both, recipes())?
            .into_iter()
            .map(|other| other.licenses)
            .collect();
        assert_eq!(licenses, [vec!["GPL-3.0-only"], vec!["MIT", "Zlib"]]);

        for refused in [
            vec![],
            vec![listed("Mesen", Some("GPL-3.0-only"))],
            vec![listed("Mesen", None), listed("Wine", None)],
            vec![listed("Mesen", None), listed("Wine", Some("Wine's"))],
        ] {
            assert!(resolve(refused, recipes()).is_err());
        }
        Ok(())
    }

    #[test]
    fn an_expression_is_cut_where_every_part_applies() -> Result<()> {
        for (expression, parts) in [
            ("MIT", vec!["MIT"]),
            ("MIT OR Apache-2.0", vec!["MIT OR Apache-2.0"]),
            ("MIT AND (ISC OR 0BSD)", vec!["MIT", "ISC OR 0BSD"]),
            ("MIT AND Zlib OR ISC", vec!["MIT AND Zlib OR ISC"]),
            ("(MIT OR ISC) AND Zlib", vec!["MIT OR ISC", "Zlib"]),
            (
                "(MIT OR (ISC AND Zlib)) AND 0BSD",
                vec!["(MIT OR (ISC AND Zlib))", "0BSD"],
            ),
        ] {
            assert_eq!(terms(expression)?, parts, "{expression}");
        }
        assert!(terms("MIT AND").is_err());
        Ok(())
    }

    #[test]
    fn the_older_names_of_packages_are_translated() {
        assert_eq!(terms_of_package("LGPL3"), ["LGPL-3.0-or-later"]);
        assert_eq!(terms_of_package("custom:BSD-like"), ["LicenseRef-BSD-like"]);
        assert_eq!(terms_of_package("MIT AND ISC"), ["MIT", "ISC"]);
    }
}
