//! The list of BathynomOS's own apps: signed with a key made for the test, as the image ships it
//! and as a drive or the network brings a newer one.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, mpsc};
use std::thread;

use bathynomos_games::SystemId;
use bathynomos_library::{
    BathynomosApps, DriveContents, FetchFailed, Fetcher, GameTypes, Interrupt, Library, ListError,
    LookError, NotInstalled, Offer, Place, Reason, Standing,
};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

/// An image with a list, a console and a drive.
struct Bench {
    dir: TempDir,
}

impl Bench {
    fn new() -> Result<Self> {
        let bench = Self {
            dir: tempfile::tempdir()?,
        };
        bench.make_key("key", "keyring.pgp")?;
        Ok(bench)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn gpg(&self, key: &str, arguments: &[&str]) -> TestResult {
        let output = Command::new("gpg")
            .args(["--batch", "--quiet", "--homedir"])
            .arg(self.path(key))
            .args(arguments)
            .current_dir(self.dir.path())
            .output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into())
        }
    }

    /// Makes the directory of a key.
    fn make_dir(&self, key: &str) -> std::io::Result<()> {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new().mode(0o700).create(self.path(key))
    }

    fn make_key(&self, key: &str, keyring: &str) -> TestResult {
        self.make_dir(key)?;
        let options = ["--passphrase", "", "--quick-generate-key", "Test"];
        self.gpg(key, &[&options[..], &["ed25519", "sign", "never"]].concat())?;
        self.gpg(key, &["--export", "--output", keyring])
    }

    /// Publishes in the directory `at` the list `number`, signed with `key`, of the app
    /// `bathynomos-films` whose recipe has this content. Gives the file of the recipe.
    fn publish(
        &self,
        at: &str,
        number: u64,
        recipe: impl AsRef<[u8]>,
        key: &str,
    ) -> Result<PathBuf> {
        let recipe = recipe.as_ref();
        let dir = self.path(at);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir(&dir)?;
        let sha256: String = Sha256::digest(recipe)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        fs::write(
            dir.join("index.toml"),
            format!(
                "format = 1\nname = \"BathynomOS\"\nnumber = {number}\n\n[[recipe]]\n\
                 id = \"bathynomos-films\"\ntitle = \"Films\"\ntype = \"app\"\nrevision = {number}\n\
                 processors = [\"x86_64\", \"aarch64\"]\n\
                 file = \"films.bathynomos-recipe\"\nsize = {}\nsha256 = \"{sha256}\"\n",
                recipe.len()
            ),
        )?;
        self.sign(at, key)?;
        let file = dir.join("films.bathynomos-recipe");
        fs::write(&file, recipe)?;
        Ok(file)
    }

    fn sign(&self, at: &str, key: &str) -> TestResult {
        let (list, signature) = (format!("{at}/index.toml"), format!("{at}/index.toml.gpg"));
        self.gpg(
            key,
            &["--yes", "--detach-sign", "--output", &signature, &list],
        )
    }

    fn try_open(&self) -> Result<Option<BathynomosApps>, ListError> {
        BathynomosApps::open(
            &self.path("image"),
            &self.path("keyring.pgp"),
            &self.path("console"),
        )
    }

    fn open(&self) -> Result<BathynomosApps> {
        self.try_open()?.ok_or_else(|| "no list".into())
    }
}

/// The revision of the only app, and the content of its recipe if the console has it.
fn offered(apps: &BathynomosApps) -> Result<(u64, Option<String>)> {
    let [app] = apps.apps() else {
        return Err("one app".into());
    };
    let recipe = apps.recipe(app).map(fs::read_to_string).transpose()?;
    Ok((app.revision, recipe))
}

fn has(revision: u64, recipe: &str) -> (u64, Option<String>) {
    (revision, Some(recipe.to_owned()))
}

#[test]
fn a_console_without_a_network_or_a_drive_has_the_apps_of_its_image() -> TestResult {
    let bench = Bench::new()?;
    fs::create_dir(bench.path("image"))?;
    assert!(bench.try_open()?.is_none());

    bench.publish("image", 3, "three", "key")?;
    assert_eq!(offered(&bench.open()?)?, has(3, "three"));

    fs::write(bench.path("image/index.toml.gpg"), "")?;
    assert!(matches!(bench.try_open(), Err(ListError::Signature(_))));
    Ok(())
}

#[test]
fn the_newest_list_stays_after_a_restart_until_the_image_has_a_newer_one() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    let recipe = bench.publish("drive", 5, "five", "key")?;
    let elsewhere = bench.path("elsewhere");
    fs::rename(&recipe, &elsewhere)?;
    let mut apps = bench.open()?;
    assert!(apps.take_list(&bench.path("drive"))?);
    assert_eq!(offered(&apps)?, (5, None));
    fs::rename(&elsewhere, &recipe)?;
    assert!(apps.take_list(&bench.path("drive"))?, "it has the recipe");
    assert_eq!(offered(&apps)?, has(5, "five"));
    assert!(!apps.take_list(&bench.path("drive"))?);
    let Standing::Listed(kept) = apps.look_at(&recipe)? else {
        return Err("a recipe of the list".into());
    };
    assert!(kept.starts_with(bench.path("console")));
    fs::remove_dir_all(bench.path("drive"))?;
    assert_eq!(offered(&bench.open()?)?, has(5, "five"));

    bench.publish("image", 6, "six", "key")?;
    assert_eq!(offered(&bench.open()?)?, has(6, "six"));
    assert!(!kept.exists());
    assert_eq!(fs::read_dir(bench.path("console/lists"))?.count(), 0);
    Ok(())
}

#[test]
fn a_recipe_on_a_drive_is_bathynomos_by_a_list_of_bathynomos() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    let mut apps = bench.open()?;

    let same = bench.path("same.bathynomos-recipe");
    fs::write(&same, "three")?;
    assert!(matches!(apps.look_at(&same)?, Standing::Listed(_)));
    let other = bench.path("other.bathynomos-recipe");
    fs::write(&other, "other")?;
    assert_eq!(apps.look_at(&other)?, Standing::NotBathynomos);

    let old = bench.publish("old", 2, "two", "key")?;
    assert_eq!(apps.look_at(&old)?, Standing::Outdated);
    assert_eq!(offered(&apps)?, has(3, "three"));

    let new = bench.publish("new", 4, "four", "key")?;
    assert!(matches!(apps.look_at(&new)?, Standing::Listed(_)));
    assert_eq!(offered(&apps)?, has(4, "four"));

    let newer = bench.publish("newer", 5, "five", "key")?;
    fs::write(&newer, "four")?;
    assert_eq!(apps.look_at(&newer)?, Standing::Outdated);
    assert_eq!(offered(&apps)?, (5, None));

    assert_eq!(apps.look_at(&same)?, Standing::Outdated);

    fs::write(&new, "changed")?;
    assert_eq!(apps.look_at(&new)?, Standing::NotBathynomos);
    Ok(())
}

#[test]
fn a_list_without_a_good_signature_changes_nothing() -> TestResult {
    let bench = Bench::new()?;
    bench.make_key("stranger", "stranger.pgp")?;
    bench.publish("image", 3, "three", "key")?;
    let mut apps = bench.open()?;

    let recipe = bench.publish("drive", 9, "nine", "stranger")?;
    let refused = |result| matches!(result, Err(ListError::Signature(_)));
    assert!(refused(apps.take_list(&bench.path("drive"))));
    assert_eq!(apps.look_at(&recipe)?, Standing::NotBathynomos);

    bench.publish("drive", 4, "four", "key")?;
    let list = bench.path("drive/index.toml");
    let changed = fs::read_to_string(&list)?.replace("number = 4", "number = 9");
    fs::write(&list, changed)?;
    assert!(refused(apps.take_list(&bench.path("drive"))));

    fs::remove_file(bench.path("drive/index.toml.gpg"))?;
    let taken = apps.take_list(&bench.path("drive"));
    assert!(matches!(taken, Err(ListError::Unreadable(_))));
    assert_eq!(offered(&apps)?, has(3, "three"));
    assert_eq!(offered(&bench.open()?)?, has(3, "three"));
    Ok(())
}

#[test]
fn a_signed_index_that_is_no_list_of_bathynomos_is_refused() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    let mut apps = bench.open()?;
    fs::create_dir(bench.path("drive"))?;
    fs::write(
        bench.path("drive/index.toml"),
        "format = 1\nname = \"Example\"\n",
    )?;
    bench.sign("drive", "key")?;
    let taken = apps.take_list(&bench.path("drive"));
    assert!(matches!(taken, Err(ListError::NoNumber)));
    Ok(())
}

#[test]
fn a_kept_list_of_a_key_that_the_image_lost_is_left() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    bench.publish("drive", 9, "nine", "key")?;
    assert!(bench.open()?.take_list(&bench.path("drive"))?);

    fs::remove_file(bench.path("keyring.pgp"))?;
    bench.make_key("new-key", "keyring.pgp")?;
    bench.publish("image", 4, "four", "new-key")?;
    let mut apps = bench.open()?;
    assert_eq!(offered(&apps)?, has(4, "four"));
    bench.publish("drive", 9, "new nine", "new-key")?;
    assert!(apps.take_list(&bench.path("drive"))?);
    assert_eq!(offered(&bench.open()?)?, has(9, "new nine"));
    Ok(())
}

#[test]
fn a_kept_list_that_cannot_be_checked_once_is_not_lost() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    bench.publish("drive", 9, "nine", "key")?;
    assert!(bench.open()?.take_list(&bench.path("drive"))?);

    let signature = bench.path("console/lists/9/index.toml.gpg");
    let away = bench.path("away");
    fs::rename(&signature, &away)?;
    let mut apps = bench.open()?;
    assert_eq!(offered(&apps)?, has(3, "three"));
    bench.publish("drive", 5, "five", "key")?;
    assert!(apps.take_list(&bench.path("drive"))?);
    fs::rename(&away, &signature)?;
    assert_eq!(offered(&bench.open()?)?.0, 9);
    Ok(())
}

#[test]
fn a_clock_behind_the_key_does_not_matter() -> TestResult {
    let bench = Bench::new()?;
    let options = ["--faked-system-time", "20400101T000000", "--passphrase", ""];
    let key = ["--quick-generate-key", "Later", "ed25519", "sign", "never"];
    fs::remove_file(bench.path("keyring.pgp"))?;
    bench.make_dir("later")?;
    bench.gpg("later", &[&options[..], &key[..]].concat())?;
    bench.gpg("later", &["--export", "--output", "keyring.pgp"])?;
    bench.publish("image", 3, "three", "key")?;
    fs::remove_file(bench.path("image/index.toml.gpg"))?;
    let sign = ["--detach-sign", "--output", "image/index.toml.gpg"];
    let list = ["image/index.toml"];
    bench.gpg("later", &[&options[..2], &sign[..], &list[..]].concat())?;
    assert_eq!(offered(&bench.open()?)?, has(3, "three"));
    Ok(())
}

#[test]
fn what_a_power_cut_left_is_cleared() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    drop(bench.open()?);
    fs::create_dir(bench.path("console/incoming"))?;
    fs::write(bench.path("console/incoming/index.toml"), "for")?;
    drop(bench.open()?);
    assert!(!Path::exists(&bench.path("console/incoming")));
    Ok(())
}

#[test]
fn a_damaged_recipe_is_replaced() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    let recipe = bench.publish("drive", 5, "five", "key")?;
    let mut apps = bench.open()?;
    let Standing::Listed(kept) = apps.look_at(&recipe)? else {
        return Err("a recipe of the list".into());
    };
    fs::write(kept, "f")?;
    assert_eq!(offered(&apps)?, (5, None));
    apps.take_list(&bench.path("drive"))?;
    assert_eq!(offered(&apps)?, has(5, "five"));
    Ok(())
}

#[test]
fn a_newer_list_is_told_even_when_its_recipes_cannot_be_kept() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    bench.publish("drive", 5, "five", "key")?;
    let mut apps = bench.open()?;
    fs::remove_dir(bench.path("console/recipes"))?;
    assert!(apps.take_list(&bench.path("drive"))?);
    assert_eq!(offered(&apps)?, (5, None));
    Ok(())
}

#[test]
fn a_recipe_beside_something_else_than_a_list_is_not_bathynomos() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    let mut apps = bench.open()?;
    let recipe = bench.publish("drive", 4, "four", "key")?;
    let list = bench.path("drive/index.toml");
    fs::write(&list, "#".repeat(2 * 1024 * 1024))?;
    assert_eq!(apps.look_at(&recipe)?, Standing::NotBathynomos);
    fs::remove_file(&list)?;
    fs::create_dir(&list)?;
    assert_eq!(apps.look_at(&recipe)?, Standing::NotBathynomos);
    fs::remove_dir(&list)?;
    std::os::unix::fs::symlink("index.toml", &list)?;
    assert_eq!(apps.look_at(&recipe)?, Standing::NotBathynomos);

    fs::remove_dir_all(bench.path("console"))?;
    bench.publish("drive", 4, "four", "key")?;
    assert!(matches!(apps.look_at(&recipe), Err(ListError::Io(_))));
    Ok(())
}

/// Stands for a web server that has the files of a directory. It goes after the last of them
/// while that directory has a file "gone".
struct Server(PathBuf);

const ADDRESS: &str = "https://example.org/latest";

impl Fetcher for Server {
    fn fetch(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        _progress: &mut dyn FnMut(u64),
        is_stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<(), FetchFailed> {
        if is_stopped() {
            return Err(FetchFailed::Stopped);
        }
        let name = url.strip_prefix(ADDRESS).ok_or(FetchFailed::Unreachable)?;
        let served = fs::read(self.0.join(name.trim_start_matches('/')));
        let served = served.map_err(|_| match self.0.join("gone").exists() {
            true => FetchFailed::Unreachable,
            false => FetchFailed::NotGiven,
        })?;
        if served.len() as u64 > limit {
            return Err(FetchFailed::NotGiven);
        }
        fs::write(file, served).map_err(|_| FetchFailed::Failed)
    }
}

#[test]
fn a_newer_list_comes_from_a_server_with_its_recipes() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    fs::write(bench.path("image/address"), format!("{ADDRESS}\n"))?;
    let recipe = bench.publish("server", 5, "five", "key")?;
    let server = Server(bench.path("server"));
    let apps = Mutex::new(bench.open()?);
    let look = || BathynomosApps::look_online(&apps, &server, &|| false);
    let now = || offered(&*apps.lock().map_err(|_| "poisoned")?);

    let stopped = BathynomosApps::look_online(&apps, &server, &|| true);
    assert!(matches!(
        stopped,
        Err(LookError::Fetch(FetchFailed::Stopped))
    ));

    // The network goes before the recipe came: the list of before still offers its own.
    fs::remove_file(&recipe)?;
    fs::write(bench.path("server/gone"), "")?;
    assert!(matches!(
        look(),
        Err(LookError::Fetch(FetchFailed::Unreachable))
    ));
    assert_eq!(now()?, has(3, "three"));

    fs::remove_file(bench.path("server/gone"))?;
    fs::write(&recipe, "fake")?;
    assert!(look()?);
    assert_eq!(now()?, (5, None));
    fs::write(&recipe, "five")?;
    assert!(look()?, "it brought the recipe");
    assert!(!look()?);
    assert_eq!(now()?, has(5, "five"));

    bench.publish("server", 4, "four", "key")?;
    assert!(!look()?);
    assert_eq!(now()?, has(5, "five"));
    fs::remove_file(bench.path("server/index.toml"))?;
    assert!(matches!(
        look(),
        Err(LookError::Fetch(FetchFailed::NotGiven))
    ));
    assert!(!bench.path("console/online").exists());
    assert_eq!(offered(&bench.open()?)?, has(5, "five"));
    Ok(())
}

/// The SHA-256 of what a recipe downloads, the text "films".
const FILMS: &str = "db944067d6c7762bee2cd7cc3c55e9f35ccea4e885fa17930856aefe784a1b52";

/// The file of a recipe with this id.
fn recipe(id: &str, revision: u64) -> Result<Vec<u8>> {
    recipe_of("format = 1", id, revision)
}

fn recipe_of(format: &str, id: &str, revision: u64) -> Result<Vec<u8>> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file("recipe.toml", SimpleFileOptions::default())?;
    write!(
        archive,
        "{format}\nid = \"{id}\"\nrevision = {revision}\ntype = \"app\"\ntitle = \"Films\"\n\
         version = \"1.0\"\nlicence = \"MIT\"\nsources = \"https://example.org/films\"\n\
         build = \"official\"\nprocessors = [\"x86_64\", \"aarch64\"]\n\
         exec = [\"{{program}}/films\"]\n\n[[download]]\n\
         url = \"https://example.org/films\"\nsize = 5\nsha256 = \"{}\"\n\
         kind = \"file\"\nname = \"films\"\n",
        FILMS
    )?;
    Ok(archive.finish()?.into_inner())
}

/// The id and the revision of a recipe.
type Version = (String, u64);

/// The recipes that a scan of the directory `drive` takes, but for those outdated, and why it
/// refuses the others.
fn scanned(library: &Library, drive: PathBuf) -> Result<(Vec<Version>, Vec<Reason>)> {
    let scan = library.scan(
        &[drive],
        &GameTypes::known(&[SystemId::Native]),
        &Interrupt::new(),
        |_| {},
    )?;
    let DriveContents {
        recipes, refused, ..
    } = scan.ok_or("interrupted")?;
    let current = recipes
        .into_iter()
        .filter(|found| found.offer == Offer::Current);
    let recipes = current.map(|found| found.recipe);
    Ok((
        recipes.map(|recipe| (recipe.id, recipe.revision)).collect(),
        refused.into_iter().map(|refused| refused.reason).collect(),
    ))
}

#[test]
fn a_drive_has_bathynomos_apps_only_by_a_list_of_bathynomos() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, recipe("bathynomos-films", 3)?, "key")?;
    fs::create_dir(bench.path("drive"))?;
    let open = || Library::open(&bench.path("data"), Path::new("catalog"), Path::new("disc"));
    let scan = |library: &Library| scanned(library, bench.path("drive"));
    let films = |revision| ("bathynomos-films".to_owned(), revision);

    let third = bench.publish("drive/three", 3, recipe("bathynomos-films", 3)?, "key")?;
    fs::write(
        bench.path("drive/other.bathynomos-recipe"),
        recipe("other-films", 1)?,
    )?;
    fs::write(
        bench.path("drive/fake.bathynomos-recipe"),
        recipe("bathynomos-films", 9)?,
    )?;
    let other = ("other-films".to_owned(), 1);
    let unknown = Reason::NotRecognised;
    assert_eq!(scan(&open()?)?, (vec![other.clone()], vec![unknown; 2]));

    let library = open()?.with_bathynomos_apps(bench.open()?);
    let (mut taken, refused) = scan(&library)?;
    taken.sort();
    assert_eq!((taken, refused), (vec![films(3), other], vec![unknown]));

    fs::remove_file(bench.path("drive/other.bathynomos-recipe"))?;
    fs::remove_file(bench.path("drive/fake.bathynomos-recipe"))?;
    bench.publish("drive/five", 5, recipe("bathynomos-films", 5)?, "key")?;
    for _ in 0..2 {
        assert_eq!(scan(&library)?, (vec![films(5)], vec![]));
    }
    let interrupt = Interrupt::new();
    let drive = [bench.path("drive")];
    let scan = library.scan(
        &drive,
        &GameTypes::known(&[SystemId::Native]),
        &interrupt,
        |_| {},
    )?;
    let recipes = scan.ok_or("interrupted")?.recipes;
    let old = recipes
        .iter()
        .find(|found| found.path == third)
        .ok_or("no app")?;
    assert_eq!(old.offer, Offer::Outdated);
    let installed =
        library.install_program(old, &BTreeMap::new(), Place::Console, &interrupt, |_| {});
    assert!(matches!(installed, Err(NotInstalled::Outdated)));

    let found = library.found_bathynomos_apps().ok_or("no list")?;
    let [found] = found.as_slice() else {
        return Err("one app".into());
    };
    assert_eq!(found.recipe.revision, 5);
    assert_eq!(found.parts.downloads, [Vec::<PathBuf>::new()]);

    fs::write(bench.path("drive/films"), "films")?;
    let scan = library.scan(
        &drive,
        &GameTypes::known(&[SystemId::Native]),
        &interrupt,
        |_| {},
    )?;
    let recipes = scan.ok_or("interrupted")?.recipes;
    let current = recipes.iter().find(|found| found.offer == Offer::Current);
    let installed = library.install_program(
        current.ok_or("no app")?,
        &BTreeMap::new(),
        Place::Console,
        &interrupt,
        |_| {},
    );
    installed.map_err(|error| format!("{error:?}"))?;
    let (_, revision) = library
        .installed_program("bathynomos-films")?
        .ok_or("no app")?;
    assert_eq!(revision, 5);

    bench.publish("drive/six", 6, recipe("bathynomos-books", 6)?, "key")?;
    let list = bench.path("drive/six/index.toml");
    let books = fs::read_to_string(&list)?.replace("bathynomos-films", "bathynomos-books");
    fs::write(&list, books)?;
    bench.sign("drive/six", "key")?;
    let scan = library.scan(
        &drive,
        &GameTypes::known(&[SystemId::Native]),
        &interrupt,
        |_| {},
    )?;
    let recipes = scan.ok_or("interrupted")?.recipes;
    let films = recipes
        .iter()
        .find(|found| found.recipe.revision == 5)
        .ok_or("no app")?;
    assert_eq!(films.offer, Offer::Withdrawn);
    let installed =
        library.install_program(films, &BTreeMap::new(), Place::Console, &interrupt, |_| {});
    assert!(matches!(installed, Err(NotInstalled::Withdrawn)));
    Ok(())
}

/// Stands for a server that is lost while it is asked for the first time.
struct Lost {
    asked: mpsc::Sender<()>,
    go_on: Mutex<mpsc::Receiver<()>>,
}

impl Fetcher for Lost {
    fn fetch(
        &self,
        _url: &str,
        _file: &Path,
        _limit: u64,
        _progress: &mut dyn FnMut(u64),
        _is_stopped: &dyn Fn() -> bool,
    ) -> std::result::Result<(), FetchFailed> {
        let go_on = self.go_on.lock().map_err(|_| FetchFailed::Failed)?;
        self.asked.send(()).map_err(|_| FetchFailed::Failed)?;
        go_on.recv().map_err(|_| FetchFailed::Failed)?;
        Err(FetchFailed::Unreachable)
    }
}

#[test]
fn a_look_asked_for_during_one_that_fails_is_made_after_it() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, "three", "key")?;
    fs::write(bench.path("image/address"), format!("{ADDRESS}\n"))?;
    let (asked, asks) = mpsc::channel();
    let (go_on, goes_on) = mpsc::channel();
    let library = Library::open(&bench.path("data"), Path::new("catalog"), Path::new("disc"))?
        .with_bathynomos_apps(bench.open()?)
        .with_fetcher(Lost {
            asked,
            go_on: Mutex::new(goes_on),
        });
    let look = || library.look_for_bathynomos_apps(&|| false);
    thread::scope(|scope| {
        let first = scope.spawn(look);
        asks.recv()?;
        assert!(matches!(look(), Err(LookError::UnderWay)));
        go_on.send(())?;
        asks.recv()?;
        go_on.send(())?;
        let failed = first.join().map_err(|_| "panicked")?;
        assert!(matches!(
            failed,
            Err(LookError::Fetch(FetchFailed::Unreachable))
        ));
        assert!(asks.try_recv().is_err(), "once more only");
        Ok(())
    })
}

#[test]
fn a_recipe_is_what_the_list_says_or_is_not_offered() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 3, recipe("bathynomos-films", 2)?, "key")?;
    bench.publish("drive", 3, recipe("bathynomos-films", 2)?, "key")?;
    let library = Library::open(&bench.path("data"), Path::new("catalog"), Path::new("disc"))?
        .with_bathynomos_apps(bench.open()?);
    assert_eq!(library.found_bathynomos_apps(), Some(Vec::new()));
    let refused = vec![Reason::NotRecognised];
    assert_eq!(scanned(&library, bench.path("drive"))?, (vec![], refused));
    Ok(())
}

#[test]
fn an_app_for_a_newer_bathynomos_leaves_the_others_of_the_list() -> TestResult {
    let bench = Bench::new()?;
    bench.publish("image", 1, recipe("bathynomos-films", 1)?, "key")?;
    let next = recipe_of("format = 1000", "bathynomos-next", 1)?;
    let sha256: String = Sha256::digest(&next)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    fs::write(bench.path("image/next.bathynomos-recipe"), &next)?;
    let list = bench.path("image/index.toml");
    let both = format!(
        "{}\n[[recipe]]\nid = \"bathynomos-next\"\ntitle = \"Next\"\ntype = \"app\"\nrevision = 1\n\
         processors = [\"x86_64\", \"aarch64\"]\n\
         file = \"next.bathynomos-recipe\"\nsize = {}\nsha256 = \"{sha256}\"\n",
        fs::read_to_string(&list)?,
        next.len()
    );
    fs::write(&list, both)?;
    bench.sign("image", "key")?;
    let apps = bench.open()?;
    assert_eq!(apps.apps().len(), 2);
    let library = Library::open(
        &bench.path("data"),
        &bench.path("catalog"),
        Path::new("/nonexistent"),
    )?
    .with_bathynomos_apps(apps);
    let found = library.found_bathynomos_apps().ok_or("no list")?;
    let ids: Vec<_> = found.iter().map(|found| &found.recipe.id).collect();
    assert_eq!(ids, ["bathynomos-films"]);
    Ok(())
}
