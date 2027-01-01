//! The format of indexes: what a whole one says, and what is refused.

use bathynomos_recipe::{Index, Kind, Processor, RecipeError};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const CATALOGUE: &str = r#"
format = 1
name = "Example recipes"

[[recipe]]
id = "example-quest"
title = { en = "Example Quest", fr = "La Quête" }
type = "game"
revision = 3
processors = ["x86_64", "aarch64"]
file = "games/example-quest.bathynomos-recipe"
size = 40000
sha256 = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
"#;

const OWN: &str = r#"
format = 1
name = "BathynomOS"
number = 7

[[recipe]]
id = "bathynomos-films"
title = "BathynomOS Films"
type = "app"
revision = 2
processors = ["x86_64", "aarch64"]
file = "bathynomos-films.bathynomos-recipe"
size = 40000
sha256 = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
"#;

/// The index with `from`, which it has once, replaced by `to`.
fn changed(index: &str, from: &str, to: &str) -> String {
    assert_eq!(index.matches(from).count(), 1, "{from}");
    index.replace(from, to)
}

#[test]
fn a_catalogue_is_read_whole() -> TestResult {
    let index = Index::parse(CATALOGUE)?;
    assert_eq!(
        (index.name.as_str(), index.number),
        ("Example recipes", None)
    );
    let [quest] = index.recipes.as_slice() else {
        return Err("one recipe".into());
    };
    assert_eq!((quest.id.as_str(), quest.revision), ("example-quest", 3));
    assert_eq!(quest.title.in_language("fr"), "La Quête");
    assert_eq!(quest.kind, Kind::Game);
    assert_eq!(quest.file, "games/example-quest.bathynomos-recipe");
    assert_eq!(quest.size, 40_000);
    assert_eq!(quest.sha256[..3], [0x00, 0x11, 0x22]);
    Ok(())
}

#[test]
fn an_engine_is_listed_apart_from_the_programs() -> TestResult {
    let engine = |id: &str| {
        let engine = changed(CATALOGUE, "\"game\"", "\"engine\"");
        Index::parse(&changed(&engine, "\"example-quest\"", &format!("\"{id}\"")))
    };
    let index = engine("example-engine")?;
    assert!(index.recipes.is_empty());
    let [listed] = index.engines.as_slice() else {
        return Err("one engine".into());
    };
    assert_eq!((listed.id.as_str(), listed.revision), ("example-engine", 3));
    // Its id is that of a directory and of a program that runs.
    assert!(matches!(
        engine(&"e".repeat(33)),
        Err(RecipeError::Invalid(_))
    ));
    Ok(())
}

#[test]
fn the_list_of_bathynomos_apps_has_a_number() -> TestResult {
    let index = Index::parse(OWN)?;
    assert_eq!(index.number, Some(7));
    assert_eq!(index.recipes[0].kind, Kind::App);

    let empty = Index::parse("format = 1\nname = \"BathynomOS\"\nnumber = 1\n")?;
    assert!(empty.recipes.is_empty());
    Ok(())
}

#[test]
fn a_recipe_of_an_unknown_type_is_left_out() -> TestResult {
    for (index, id, kind) in [
        (CATALOGUE, "example-quest", "game"),
        (OWN, "bathynomos-films", "app"),
    ] {
        let recipe = index.split_once("[[recipe]]").map(|(_, recipe)| recipe);
        let unknown = changed(
            recipe.ok_or("a recipe")?,
            &format!("\"{kind}\""),
            "\"store\"",
        );
        let unknown = changed(&unknown, &format!("\"{id}\""), &format!("\"{id}-store\""));
        let read = Index::parse(&format!("{index}\n[[recipe]]{unknown}"))?;
        let ids: Vec<_> = read.recipes.iter().map(|recipe| &recipe.id).collect();
        assert_eq!(ids, [id]);

        let twice = unknown.replace(&format!("{id}-store"), id);
        let twice = Index::parse(&format!("{index}\n[[recipe]]{twice}"));
        assert!(matches!(twice, Err(RecipeError::Invalid(_))));
    }
    for (index, kind, from, to) in [
        (
            CATALOGUE,
            "game",
            "\"example-quest\"",
            "\"bathynomos-quest\"",
        ),
        (OWN, "app", "\"bathynomos-films\"", "\"example-films\""),
        (CATALOGUE, "game", "games/", "../"),
        (CATALOGUE, "game", "0011223344", "0011"),
    ] {
        let unknown = changed(index, &format!("\"{kind}\""), "\"store\"");
        let refused = Index::parse(&unknown.replacen(from, to, 1));
        let refused = matches!(
            refused,
            Err(RecipeError::Invalid(_) | RecipeError::NotBathynomos(_))
        );
        assert!(refused, "{to:?}");
    }
    Ok(())
}

#[test]
fn a_processor_gets_the_recipes_that_are_for_it() -> TestResult {
    let both = "[\"x86_64\", \"aarch64\"]";
    let of = |index: &str, processors: &str| Index::parse(&changed(index, both, processors));
    let engine = changed(CATALOGUE, "\"game\"", "\"engine\"");
    for index in [CATALOGUE, OWN, &engine] {
        let on = |processors: &str, processor| {
            let index = of(index, processors)?.on(processor);
            Ok::<_, RecipeError>(index.recipes.len() + index.engines.len())
        };
        assert_eq!(on(both, Processor::Aarch64)?, 1);
        assert_eq!(on("[\"x86_64\"]", Processor::X86_64)?, 1);
        assert_eq!(on("[\"x86_64\"]", Processor::Aarch64)?, 0);
        // One that this version does not know leaves the others.
        assert_eq!(on("[\"riscv64\", \"aarch64\"]", Processor::Aarch64)?, 1);
        assert_eq!(on("[\"riscv64\"]", Processor::X86_64)?, 0);
        for wrong in ["3", "[]", "[\"x86_64\", \"x86_64\"]"] {
            let refused = of(index, wrong);
            assert!(
                matches!(
                    refused,
                    Err(RecipeError::Invalid(_) | RecipeError::Syntax(..))
                ),
                "{wrong}"
            );
        }
    }
    Ok(())
}

#[test]
fn only_bathynomos_list_bears_its_name() {
    for (index, from, to) in [
        (OWN, "number = 7\n", ""),
        (OWN, "\"bathynomos-films\"", "\"example-films\""),
        (CATALOGUE, "\"example-quest\"", "\"bathynomos-quest\""),
        (CATALOGUE, "Example recipes", "The BATHYNOMOS recipes"),
    ] {
        let refused = Index::parse(&changed(index, from, to));
        assert!(
            matches!(refused, Err(RecipeError::NotBathynomos(_))),
            "{to:?}"
        );
    }
    for other in ["game", "engine"] {
        let index = changed(OWN, "type = \"app\"", &format!("type = \"{other}\""));
        assert!(matches!(Index::parse(&index), Err(RecipeError::Invalid(_))));
    }
}

#[test]
fn an_index_that_breaks_the_format_is_refused() {
    let again = CATALOGUE.split_once("[[recipe]]").map(|(_, recipe)| recipe);
    let twice = format!("{CATALOGUE}\n[[recipe]]{}", again.unwrap_or_default());
    assert!(matches!(Index::parse(&twice), Err(RecipeError::Invalid(_))));
    assert_eq!(
        Index::parse(&changed(CATALOGUE, "format = 1", "format = 2")),
        Err(RecipeError::NewerFormat(2))
    );
    let long = format!("{CATALOGUE}#{}", "x".repeat(1024 * 1024));
    assert!(matches!(Index::parse(&long), Err(RecipeError::Invalid(_))));
    for (from, to) in [
        ("format = 1", ""),
        ("\"Example recipes\"", "\" \""),
        ("revision = 3", "revision = 0"),
        ("size = 40000", "size = 0"),
        ("size = 40000", "bytes = 40000"),
        ("\"game\"", "3"),
        ("games/", "../"),
        ("0011223344", "0011"),
    ] {
        let index = CATALOGUE.replacen(from, to, 1);
        assert_ne!(index, CATALOGUE, "{from}");
        assert!(
            matches!(
                Index::parse(&index),
                Err(RecipeError::Invalid(_) | RecipeError::Syntax(..))
            ),
            "{to:?}"
        );
    }
}
