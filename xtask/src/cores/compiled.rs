//! The source files a program is compiled from, by the dependency files
//! (`-MMD`) that the compiler leaves beside the objects.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use crate::licenses::files::files_under;

/// Every file under `source` that its objects are compiled from, headers
/// included, sorted and relative to `source`. Fails when an object has no
/// dependency file: what it contains would go unnoticed.
pub fn sources(source: &Path) -> Result<Vec<PathBuf>> {
    sources_of(source, source, source)
}

/// The same for the objects of `build` only, a directory of `source`, some of which may
/// have been compiled from the directory `other`, if it exists.
pub fn sources_of(source: &Path, build: &Path, other: &Path) -> Result<Vec<PathBuf>> {
    let resolved = |path: &Path| {
        path.canonicalize()
            .with_context(|| format!("failed to resolve {}", path.display()))
    };
    let root = resolved(source)?;
    let build = resolved(build)?;
    let objects: Vec<_> = files_under(&build)?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "o"))
        .filter(|path| !is_compiler_test(path))
        .collect();
    ensure!(!objects.is_empty(), "the build left no object");
    let mut sources = BTreeSet::new();
    for object in objects {
        let object = build.join(object);
        let dependencies = dependency_file(&object).with_context(|| {
            format!(
                "{} has no dependency file: the recipe must compile with -MMD",
                object.display()
            )
        })?;
        let text = fs::read_to_string(&dependencies)
            .with_context(|| format!("failed to read {}", dependencies.display()))?;
        let names = prerequisites(&text);
        ensure!(
            !names.is_empty(),
            "{} names no file",
            dependencies.display()
        );
        for name in names {
            let path = resolve(&name, &dependencies, &root, other)
                .with_context(|| dependencies.display().to_string())?;
            // The rest is the system's: the headers of the C library and of the compiler.
            if let Ok(path) = path.strip_prefix(&root) {
                sources.insert(path.to_owned());
            }
        }
    }
    Ok(sources.into_iter().collect())
}

/// Whether an object is of the program with which CMake tests the compiler's
/// link-time optimisation, which is no part of the library.
fn is_compiler_test(object: &Path) -> bool {
    object.components().any(|component| {
        component
            .as_os_str()
            .as_encoded_bytes()
            .starts_with(b"_CMakeLTOTest-")
    })
}

/// The dependency file of `a.o`: `a.d`, or `a.o.d` as CMake names it.
fn dependency_file(object: &Path) -> Option<PathBuf> {
    [object.with_extension("d"), object.with_extension("o.d")]
        .into_iter()
        .find(|path| path.is_file())
}

/// The prerequisites of the first rule of a dependency file. The rules that
/// follow, if any, are the empty ones that `-MP` adds for the headers.
fn prerequisites(text: &str) -> Vec<String> {
    let text = text.replace("\\\n", " ");
    let rule = text.lines().next().unwrap_or_default();
    let Some((_, names)) = rule.split_once(": ") else {
        return Vec::new();
    };
    names
        .replace("\\ ", "\0")
        .split_whitespace()
        .map(|name| {
            name.replace('\0', " ")
                .replace("\\#", "#")
                .replace("$$", "$")
        })
        .collect()
}

/// The file that `name` stands for. The compiler gives relative names from the
/// directory it ran in, which the dependency file does not say: the name is tried
/// from each parent of that file and from `other`, and must lead to one file only.
fn resolve(name: &str, dependencies: &Path, root: &Path, other: &Path) -> Result<PathBuf> {
    let found: BTreeSet<_> = dependencies
        .ancestors()
        .skip(1)
        .take_while(|directory| directory.starts_with(root))
        .chain([other])
        .filter_map(|directory| directory.join(name).canonicalize().ok())
        .collect();
    let mut found = found.into_iter();
    match (found.next(), found.next()) {
        (Some(path), None) => Ok(path),
        (None, _) => bail!("{name} is missing"),
        (Some(one), Some(other)) => bail!("{name} may be {} or {}", one.display(), other.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> Result<tempfile::TempDir> {
        let root = tempfile::tempdir()?;
        for (name, text) in files {
            let path = root.path().join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, text)?;
        }
        Ok(root)
    }

    #[test]
    fn the_sources_are_those_of_every_object() -> Result<()> {
        let root = tree(&[
            ("core/a.c", ""),
            ("core/a #b.h", ""),
            ("core/unused.c", ""),
            ("port/main.c", ""),
            ("port/obj/main.o", ""),
            // Compiled from `port`, with the C library's headers.
            (
                "port/obj/main.d",
                "obj/main.o: main.c \\\n ../core/a\\ \\#b.h /dev/null\n\nmain.h:\n",
            ),
            ("build/CMakeFiles/_CMakeLTOTest-C/bin/main.c.o", ""),
            ("build/CMakeFiles/core.dir/a.c.o", ""),
            ("build/CMakeFiles/core.dir/a.c.o.d", "a.c.o: ../core/a.c\n"),
        ])?;
        assert_eq!(
            sources(root.path())?,
            ["core/a #b.h", "core/a.c", "port/main.c"].map(PathBuf::from)
        );
        Ok(())
    }

    #[test]
    fn the_objects_can_be_those_of_one_build() -> Result<()> {
        let root = tree(&[
            ("a.h", ""),
            ("lib/a.c", ""),
            ("second/src/b.c", ""),
            ("build/one/a.o", ""),
            ("build/one/a.d", "a.o: lib/a.c a.h\n"),
            ("build/one/second/b.o", ""),
            ("build/one/second/b.d", "b.o: src/b.c ../a.h\n"),
            ("build/two/c.o", ""),
        ])?;
        let source = root.path();
        assert_eq!(
            sources_of(source, &source.join("build/one"), &source.join("second"))?,
            ["a.h", "lib/a.c", "second/src/b.c"].map(PathBuf::from)
        );
        Ok(())
    }

    #[test]
    fn an_object_of_unknown_sources_is_refused() -> Result<()> {
        let error = |files| -> Result<String> {
            Ok(sources(tree(files)?.path())
                .err()
                .map_or_else(|| "accepted".to_owned(), |error| format!("{error:#}")))
        };
        assert!(error(&[("a.c", "")])?.contains("no object"));
        assert!(error(&[("a.o", "")])?.contains("-MMD"));
        assert!(error(&[("a.o", ""), ("a.d", "a.o: a.c\n")])?.contains("a.c is missing"));
        assert!(error(&[("a.o", ""), ("a.d", "")])?.contains("names no file"));
        assert!(
            error(&[
                ("a.c", ""),
                ("b/a.c", ""),
                ("b/a.o", ""),
                ("b/a.d", "a.o: a.c\n")
            ])?
            .contains("a.c may be")
        );
        Ok(())
    }
}
