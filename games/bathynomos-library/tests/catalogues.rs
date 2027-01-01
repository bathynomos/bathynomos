//! Catalogues that a player adds, from a server that this test stands for.

use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::slice;

use bathynomos_games::PlayerEngineDirs;
use bathynomos_library::{
    Catalogue, CatalogueAddress, CatalogueError, Catalogues, FetchFailed, Fetcher, RecipeFileError,
};
use bathynomos_recipe::{Index, ListedEngine, RecipeError};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Stands for the server of `example.org`, which has the files of a directory. It cannot be
/// reached while there is none.
struct Server(PathBuf);

impl Fetcher for Server {
    fn fetch(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        _progress: &mut dyn FnMut(u64),
        _is_stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<(), FetchFailed> {
        let path = url.strip_prefix("https://example.org/");
        let path = path.filter(|_| self.0.exists());
        let served = fs::read(self.0.join(path.ok_or(FetchFailed::Unreachable)?));
        let served = served.map_err(|_| FetchFailed::NotGiven)?;
        if served.len() as u64 > limit {
            return Err(FetchFailed::NotGiven);
        }
        fs::write(file, served).map_err(|_| FetchFailed::Failed)
    }

    fn fetch_index(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        is_stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<String, FetchFailed> {
        self.fetch(url, file, limit, &mut |_| {}, is_stopped)?;
        // Where the address leads to.
        let origin = fs::read_to_string(self.0.join("origin"));
        Ok(origin.unwrap_or_else(|_| url.to_owned()))
    }
}

struct Bench {
    dir: TempDir,
    server: Server,
    address: CatalogueAddress,
}

const WELL_KNOWN: &str = ".well-known/bathynomos-recipes";

impl Bench {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let server = Server(dir.path().join("server"));
        fs::create_dir_all(server.0.join(WELL_KNOWN))?;
        Ok(Self {
            dir,
            server,
            address: CatalogueAddress::parse("example.org").ok_or("no address")?,
        })
    }

    fn open(&self) -> Result<Catalogues> {
        Ok(Catalogues::open(&self.dir.path().join("catalogues"))?)
    }

    /// Publishes this file of the catalogue.
    fn publish(&self, name: &str, content: impl AsRef<[u8]>) -> Result {
        Ok(fs::write(
            self.server.0.join(WELL_KNOWN).join(name),
            content,
        )?)
    }

    /// Publishes the revision `revision` of a recipe, under an index that says so.
    fn publish_quest(&self, revision: u64) -> Result<Vec<u8>> {
        let recipe = recipe("example-quest", revision)?;
        self.publish("quest.bathynomos-recipe", &recipe)?;
        self.publish("index.toml", index(revision, &recipe))?;
        Ok(recipe)
    }

    fn ask(&self, catalogues: &Catalogues) -> std::result::Result<Index, CatalogueError> {
        let answer = catalogues.ask(&self.address, &self.server, &|| false)?;
        catalogues.add(&self.address, Some(&answer))?;
        Ok(answer.index)
    }
}

fn recipe(id: &str, revision: u64) -> Result<Vec<u8>> {
    recipe_of("format = 1", id, revision)
}

fn recipe_of(format: &str, id: &str, revision: u64) -> Result<Vec<u8>> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file("recipe.toml", SimpleFileOptions::default())?;
    write!(
        archive,
        "{format}\nid = \"{id}\"\nrevision = {revision}\ntype = \"game\"\ntitle = \"Quest\"\n\
         version = \"1.0\"\nlicence = \"MIT\"\nsources = \"https://example.org/quest\"\n\
         build = \"official\"\nprocessors = [\"x86_64\", \"aarch64\"]\n\
         exec = [\"{{program}}/quest\"]\n\n[[download]]\n\
         url = \"https://example.org/quest\"\nsize = 5\nsha256 = \"{}\"\n\
         kind = \"file\"\nname = \"quest\"\n",
        "0".repeat(64)
    )?;
    Ok(archive.finish()?.into_inner())
}

/// An index that offers `recipe` as this revision of the quest.
fn index(revision: u64, recipe: &[u8]) -> String {
    let digest = Sha256::digest(recipe);
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "format = 1\nname = \"Example recipes\"\n\n[[recipe]]\nid = \"example-quest\"\n\
         title = \"Quest\"\ntype = \"game\"\nrevision = {revision}\n\
         processors = [\"x86_64\", \"aarch64\"]\n\
         file = \"quest.bathynomos-recipe\"\nsize = {}\nsha256 = \"{digest}\"\n",
        recipe.len()
    )
}

#[test]
fn a_catalogue_is_asked_for_before_it_is_added_and_stays_without_a_network() -> Result {
    let bench = Bench::new()?;
    bench.publish_quest(1)?;
    let catalogues = bench.open()?;
    let answer = catalogues.ask(&bench.address, &bench.server, &|| false)?;
    assert_eq!(answer.index.name, "Example recipes");
    assert_eq!(catalogues.all()?, []);

    catalogues.add(&bench.address, Some(&answer))?;
    fs::remove_dir_all(&bench.server.0)?;
    let added = Catalogue {
        address: bench.address.clone(),
        index: Some(answer.index),
    };
    let catalogues = bench.open()?;
    assert_eq!(catalogues.all()?, [added]);

    catalogues.remove(&bench.address)?;
    catalogues.remove(&bench.address)?;
    assert_eq!(bench.open()?.all()?, []);
    Ok(())
}

#[test]
fn another_server_than_the_one_of_the_address_is_told() -> Result {
    let bench = Bench::new()?;
    bench.publish_quest(1)?;
    let catalogues = bench.open()?;
    let other = |origin: &str| -> Result<Option<String>> {
        fs::write(bench.server.0.join("origin"), origin)?;
        let answer = catalogues.ask(&bench.address, &bench.server, &|| false)?;
        Ok(answer.other_server)
    };
    assert_eq!(other("https://EXAMPLE.org/elsewhere/index.toml")?, None);
    for (origin, server) in [
        ("https://files.example.net/index.toml", "files.example.net"),
        ("https://example.org:8443/index.toml", "example.org:8443"),
        (
            "https://example.org@files.example.net?a",
            "files.example.net",
        ),
    ] {
        assert_eq!(other(origin)?.as_deref(), Some(server), "{origin}");
    }
    Ok(())
}

#[test]
fn a_catalogue_of_a_drive_waits_for_its_server() -> Result {
    let bench = Bench::new()?;
    bench.publish_quest(1)?;
    let catalogues = bench.open()?;
    catalogues.add(&bench.address, None)?;
    let waiting = Catalogue {
        address: bench.address.clone(),
        index: None,
    };
    assert_eq!(catalogues.all()?, [waiting]);

    let answer = catalogues.ask(&bench.address, &bench.server, &|| false)?;
    assert!(catalogues.take(&bench.address, &answer)?);
    assert!(!catalogues.take(&bench.address, &answer)?);
    catalogues.add(&bench.address, None)?;
    assert_eq!(catalogues.all()?[0].index, Some(answer.index.clone()));

    catalogues.remove(&bench.address)?;
    assert!(!catalogues.take(&bench.address, &answer)?, "it was removed");
    assert_eq!(catalogues.all()?, []);
    Ok(())
}

#[test]
fn a_damaged_catalogue_leaves_the_others() -> Result {
    let bench = Bench::new()?;
    let catalogues = bench.open()?;
    catalogues.add(&bench.address, None)?;
    let added = bench.dir.path().join("catalogues/added");
    fs::create_dir(added.join("empty"))?;
    fs::create_dir(added.join("moved"))?;
    fs::write(added.join("moved/address"), "example.net")?;
    let kept = bench.open()?.all()?;
    let addresses: Vec<_> = kept.into_iter().map(|one| one.address).collect();
    assert_eq!(addresses, slice::from_ref(&bench.address));

    let place = fs::read_dir(&added)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .find(|place| !place.ends_with("empty") && !place.ends_with("moved"))
        .ok_or("no catalogue")?;
    fs::write(place.join("address"), b"\xff")?;
    assert_eq!(catalogues.all()?, []);
    catalogues.add(&bench.address, None)?;
    assert_eq!(catalogues.all()?.len(), 1, "it can be added again");
    Ok(())
}

#[test]
fn a_recipe_is_the_one_of_the_index_and_is_kept_until_another_takes_its_place() -> Result {
    let bench = Bench::new()?;
    bench.publish_quest(1)?;
    let catalogues = bench.open()?;
    let first = bench.ask(&catalogues)?.recipes.remove(0);
    let recipe = |listed| catalogues.recipe(&bench.address, listed, &bench.server, &|| false);

    bench.publish("quest.bathynomos-recipe", "changed")?;
    assert!(matches!(
        recipe(&first),
        Err(CatalogueError::Fetch(_) | CatalogueError::OtherRecipe)
    ));
    bench.publish_quest(1)?;
    let kept = recipe(&first)?.path;
    bench.publish("quest.bathynomos-recipe", "changed")?;
    assert_eq!(recipe(&first)?.recipe.revision, 1);

    bench.publish_quest(2)?;
    let second = bench.ask(&catalogues)?.recipes.remove(0);
    assert!(kept.exists(), "its page may be open");
    assert_eq!(recipe(&second)?.recipe.revision, 2);

    let catalogues = bench.open()?;
    assert!(!kept.exists());
    fs::remove_dir_all(&bench.server.0)?;
    let second = catalogues.recipe(&bench.address, &second, &bench.server, &|| false)?;
    assert_eq!(second.recipe.revision, 2);
    Ok(())
}

#[test]
fn an_index_does_not_pass_a_recipe_off_as_another() -> Result {
    let bench = Bench::new()?;
    let catalogues = bench.open()?;
    for (offered, id) in [
        (2, "example-quest"),
        (1, "example-other"),
        (1, "bathynomos-quest"),
    ] {
        let recipe = recipe(id, 1)?;
        bench.publish("quest.bathynomos-recipe", &recipe)?;
        bench.publish("index.toml", index(offered, &recipe))?;
        let listed = bench.ask(&catalogues)?.recipes.remove(0);
        let taken = catalogues.recipe(&bench.address, &listed, &bench.server, &|| false);
        assert!(matches!(taken, Err(CatalogueError::OtherRecipe)), "{id}");
    }
    Ok(())
}

/// The recipe of an engine, with its manifest.
fn engine_recipe() -> Result<Vec<u8>> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file("recipe.toml", SimpleFileOptions::default())?;
    write!(
        archive,
        "format = 1\nid = \"example-engine\"\nrevision = 1\ntype = \"engine\"\n\
         title = \"Example Engine\"\nversion = \"1.0\"\nlicence = \"MIT\"\n\
         sources = \"https://example.org/engine\"\nbuild = \"official\"\nprocessors = [\"x86_64\", \"aarch64\"]\n\n[[download]]\n\
         url = \"https://example.org/engine\"\nsize = 5\nsha256 = \"{}\"\n\
         kind = \"file\"\nname = \"engine\"\n",
        "0".repeat(64)
    )?;
    archive.start_file("engine.toml", SimpleFileOptions::default())?;
    write!(
        archive,
        "format = 1\nid = \"example-engine\"\nname = \"Example Engine\"\ncontrol = \"none\"\n\
         systems = [\"x-example\"]\nexec = [\"{{engine_dir}}/engine\", \"{{content}}\"]\n\n\
         [system.x-example]\nname = \"Example System\"\nextensions = [\"exa\"]\n"
    )?;
    Ok(archive.finish()?.into_inner())
}

#[test]
fn an_engine_is_the_one_of_the_index_and_is_kept() -> Result {
    let bench = Bench::new()?;
    let catalogues = bench.open()?;
    let dirs = PlayerEngineDirs {
        engines: bench.dir.path().join("engines"),
        data: bench.dir.path().join("engine-data"),
    };
    // An index that offers `recipe` as an engine of this id.
    let offer = |id: &str, revision, recipe: &[u8]| -> Result<ListedEngine> {
        bench.publish("quest.bathynomos-recipe", recipe)?;
        let index = index(revision, recipe).replace("\"game\"", "\"engine\"");
        bench.publish("index.toml", index.replace("example-quest", id))?;
        let mut index = bench.ask(&catalogues)?;
        assert_eq!(index.recipes, []);
        Ok(index.engines.remove(0))
    };
    let give = |catalogues: &Catalogues, listed: &ListedEngine| {
        catalogues.engine(&bench.address, listed, &dirs, &bench.server, &|| false)
    };

    let engine = engine_recipe()?;
    let listed = offer("example-engine", 1, &engine)?;
    let found = give(&catalogues, &listed)?;
    let given = found.engine.map_err(|reason| format!("{reason:?}"))?;
    assert_eq!((given.id(), found.size), ("example-engine", 5));
    let again = bench.open()?;
    bench.publish("quest.bathynomos-recipe", "changed")?;
    assert!(give(&again, &listed).is_ok(), "the console kept it");

    for (id, revision) in [("example-engine", 2), ("example-other", 1)] {
        let listed = offer(id, revision, &engine)?;
        let given = give(&catalogues, &listed);
        assert!(matches!(given, Err(CatalogueError::OtherRecipe)), "{id}");
    }
    let quest = offer("example-quest", 1, &recipe("example-quest", 1)?)?;
    let given = give(&catalogues, &quest);
    assert!(matches!(given, Err(CatalogueError::Recipe(_))));

    bench.publish("quest.bathynomos-recipe", &engine)?;
    let as_a_game = index(1, &engine).replace("example-quest", "example-engine");
    bench.publish("index.toml", as_a_game)?;
    let listed = bench.ask(&catalogues)?.recipes.remove(0);
    let given = catalogues.recipe(&bench.address, &listed, &bench.server, &|| false);
    assert!(matches!(given, Err(CatalogueError::Recipe(_))));
    Ok(())
}

#[test]
fn what_is_no_catalogue_is_not_offered() -> Result {
    let bench = Bench::new()?;
    let catalogues = bench.open()?;
    let missing = bench.ask(&catalogues);
    assert!(matches!(
        missing,
        Err(CatalogueError::Fetch(FetchFailed::NotGiven))
    ));
    bench.publish("index.toml", b"\xff")?;
    assert!(matches!(bench.ask(&catalogues), Err(CatalogueError::Text)));
    bench.publish("index.toml", "<html>")?;
    assert!(matches!(
        bench.ask(&catalogues),
        Err(CatalogueError::Index(_))
    ));
    for name in ["BathynomOS\"\nnumber = 1", "BathynomOS apps\""] {
        bench.publish("index.toml", format!("format = 1\nname = \"{name}\n"))?;
        let passed_off = bench.ask(&catalogues);
        assert!(matches!(passed_off, Err(CatalogueError::NotBathynomos(_))));
    }
    assert_eq!(catalogues.all()?, []);
    let left = bench.dir.path().join("catalogues/incoming");
    assert_eq!(fs::read_dir(left)?.count(), 0);
    Ok(())
}

#[test]
fn what_is_for_another_console_is_not_offered() -> Result {
    let bench = Bench::new()?;
    bench.publish_quest(1)?;
    let catalogues = bench.open()?;
    assert_eq!(bench.ask(&catalogues)?.recipes.len(), 1);

    let elsewhere = if cfg!(target_arch = "aarch64") {
        "[\"x86_64\"]"
    } else {
        "[\"aarch64\"]"
    };
    let next = index(2, &recipe("example-quest", 2)?);
    let next = next.replace("[\"x86_64\", \"aarch64\"]", elsewhere);
    bench.publish("index.toml", next)?;
    assert!(bench.ask(&catalogues)?.recipes.is_empty());
    Ok(())
}

#[test]
fn a_recipe_of_a_newer_bathynomos_leaves_the_others_of_its_catalogue() -> Result {
    let bench = Bench::new()?;
    let newer = recipe_of("format = 1000", "example-next", 1)?;
    bench.publish("next.bathynomos-recipe", &newer)?;
    let quest = recipe("example-quest", 1)?;
    bench.publish("quest.bathynomos-recipe", &quest)?;
    let next = index(1, &newer).replace("quest", "next");
    let (_, next) = next.split_once("[[recipe]]").ok_or("no recipe")?;
    let both = format!("{}\n[[recipe]]{next}", index(1, &quest));
    bench.publish("index.toml", both)?;
    let catalogues = bench.open()?;
    let offered = bench.ask(&catalogues)?.recipes;
    let given = |id: &str| {
        let mut offered = offered.iter();
        let listed = offered
            .find(|listed| listed.id == id)
            .ok_or("not offered")?;
        Ok::<_, &str>(catalogues.recipe(&bench.address, listed, &bench.server, &|| false))
    };
    assert!(given("example-quest")?.is_ok());
    assert!(matches!(
        given("example-next")?,
        Err(CatalogueError::Recipe(RecipeFileError::Recipe(
            RecipeError::NewerFormat(1000)
        )))
    ));
    Ok(())
}
