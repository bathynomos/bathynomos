//! The engines in use: those of the image and, in developer mode, those that the player
//! brings ([ADR 0020](../../../docs/adr/0020-offline-first-and-player-engines.md)).

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bathynomos_games::{ConsoleButtons, Engine, Engines, PlayerEngines, SystemId};
use bathynomos_library::{Library, known_extensions};
use tracing::{error, info};

use crate::library::Systems;
use crate::machine;
use crate::settings::Settings;
use crate::state::Input;

/// The engines that every part of the shell uses. They change together while it runs.
#[derive(Debug, Clone)]
pub struct InUse(Arc<Mutex<Loaded>>);

#[derive(Debug)]
struct Loaded {
    engines: Arc<Engines>,
    wanted: Wanted,
    /// The engine that is being removed.
    leaving: Option<String>,
}

/// What the player's settings say of the engines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    developer_mode: bool,
    /// The ids of those chosen for a system.
    chosen: HashMap<SystemId, String>,
}

impl Wanted {
    pub fn by(settings: &Settings) -> Self {
        Self {
            developer_mode: settings.preferences.developer_mode,
            chosen: settings.engine_choices.clone(),
        }
    }
}

impl InUse {
    /// The engines of the image, `shipped`, and in developer mode those that the player
    /// installed in `library`.
    pub fn load(shipped: Engines, wanted: Wanted, library: &Library) -> Self {
        let mut loaded = Loaded {
            engines: Arc::new(shipped),
            wanted,
            leaving: None,
        };
        loaded.reload(library);
        Self(Arc::new(Mutex::new(loaded)))
    }

    fn lock(&self) -> MutexGuard<'_, Loaded> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> Arc<Engines> {
        Arc::clone(&self.lock().engines)
    }

    /// The buttons of `system` as the engine `id` places them, even one of the player's that
    /// is not in use.
    pub fn buttons_of(
        &self,
        id: &str,
        system: SystemId,
        library: &Library,
    ) -> Option<ConsoleButtons> {
        let loaded = self.lock();
        let buttons = |engine: &Engine| engine.buttons(system).cloned();
        if let Some(engine) = loaded.engines.engine(id) {
            return buttons(engine);
        }
        let installed = loaded
            .read(library)
            .inspect_err(|error| error!(%error, "cannot read the engines of the player"))
            .ok()?;
        installed
            .engines()
            .iter()
            .find(|engine| engine.id() == id)
            .and_then(buttons)
    }

    /// The settings changed.
    pub fn follow(&self, wanted: Wanted, library: &Library, report: impl Fn(Input)) {
        self.change(library, report, |loaded| loaded.wanted = wanted);
    }

    /// Leaves out the engine `leaving`, which is about to be removed; none once it is.
    pub fn leave_out(&self, leaving: Option<&str>, library: &Library, report: impl Fn(Input)) {
        self.change(library, report, |loaded| {
            loaded.leaving = leaving.map(str::to_owned);
        });
    }

    /// An engine was installed.
    pub fn reload(&self, library: &Library, report: impl Fn(Input)) {
        self.change(library, report, |_| {});
    }

    /// Reports what the engines run in the order of the changes.
    fn change(&self, library: &Library, report: impl Fn(Input), change: impl FnOnce(&mut Loaded)) {
        let mut loaded = self.lock();
        change(&mut loaded);
        loaded.reload(library);
        report(Input::Systems(Systems::of(&loaded.engines)));
        machine::report_beyond(&loaded.engines, &report);
    }
}

impl Loaded {
    fn reload(&mut self, library: &Library) {
        let player = if self.wanted.developer_mode {
            self.read(library).unwrap_or_else(|error| {
                error!(%error, "cannot read the engines of the player");
                PlayerEngines::default()
            })
        } else {
            PlayerEngines::default()
        };
        info!(
            developer_mode = self.wanted.developer_mode,
            player_engines = player.engines().len(),
            "engines loaded"
        );
        self.engines = Arc::new(Engines::clone(&self.engines).with_player_engines(player));
    }

    fn read(&self, library: &Library) -> io::Result<PlayerEngines> {
        PlayerEngines::load(
            &library.engine_dirs(),
            &self.engines,
            &known_extensions(),
            self.wanted.chosen.clone(),
            self.leaving.as_deref(),
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::{fs, io};

    use bathynomos_library::GameTypes;

    use super::*;
    use crate::library::{Runner, Unusable};

    pub(crate) fn developer_mode() -> Wanted {
        Wanted {
            developer_mode: true,
            chosen: HashMap::new(),
        }
    }

    pub(crate) const MANIFEST: &str = r#"
format = 1
id = "example-runner"
name = "Example Runner"
control = "none"
import_dir = "files"
systems = ["x-example"]
exec = ["{engine_dir}/runner", "{content}"]

[system.x-example]
name = "Example System"
extensions = ["exa"]
"#;

    /// A library in `dir`.
    pub(crate) fn library(dir: &Path) -> bathynomos_library::Result<Library> {
        Library::open(
            dir,
            &dir.join("catalog"),
            Path::new(bathynomos_library::DISC_READER),
        )
    }

    /// The files of the games that only the player's engines take.
    pub(crate) fn declared(engines: &InUse) -> Vec<String> {
        let types = GameTypes::of(&engines.get());
        types.extensions().into_iter().map(str::to_owned).collect()
    }

    fn installed(library: &Library) -> io::Result<()> {
        let engine = library.engine_dirs().engines.join("example-runner");
        fs::create_dir_all(&engine)?;
        fs::write(engine.join(bathynomos_games::ENGINE_MANIFEST), MANIFEST)
    }

    #[test]
    fn two_engines_of_the_same_games_are_told_by_name() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let library = library(dir.path())?;
        installed(&library)?;
        let other = library.engine_dirs().engines.join("a-runner");
        fs::create_dir_all(&other)?;
        let manifest = MANIFEST.replace("example-runner", "a-runner");
        let manifest = manifest.replace("Example Runner", "Other Runner");
        fs::write(other.join(bathynomos_games::ENGINE_MANIFEST), manifest)?;

        let engines = InUse::load(Engines::default(), developer_mode(), &library);
        assert!(declared(&engines).is_empty());
        let mut games = crate::library::Library::default();
        games.set_systems(Systems::of(&engines.get()));
        let listed = games.installed_engines().iter();
        let listed: Vec<_> = listed.map(|it| (it.name(), it.problem.clone())).collect();
        let same = |name: &str| Some(Unusable::SameGamesAs(name.into()));
        assert_eq!(
            listed,
            [
                ("Example Runner", same("Other Runner")),
                ("Other Runner", same("Example Runner")),
            ]
        );
        Ok(())
    }

    #[test]
    fn the_engine_that_the_player_chose_runs_the_system() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let library = library(dir.path())?;
        for (id, a) in [("a-runner", "east"), ("b-runner", "north")] {
            let engine = library.engine_dirs().engines.join(id);
            fs::create_dir_all(&engine)?;
            let manifest = format!(
                r#"
format = 1
id = "{id}"
name = "{id}"
control = "none"
systems = ["gba"]
exec = ["{{engine_dir}}/runner", "{{content}}"]

[buttons.gba.original]
a = "{a}"
b = "south"
"#
            );
            fs::write(engine.join(bathynomos_games::ENGINE_MANIFEST), manifest)?;
        }
        let shipped = dir.path().join("shipped");
        fs::create_dir(&shipped)?;
        let manifest = r#"
systems = ["nes"]
exec = ["/usr/bin/shipped", "{content}"]

[buttons.nes.original]
a = "east"
b = "south"
"#;
        fs::write(shipped.join("shipped-engine.toml"), manifest)?;

        let mut settings = Settings::default();
        settings.preferences.developer_mode = true;
        let engines = InUse::load(Engines::load(&shipped)?, Wanted::by(&settings), &library);
        let of_the_image = engines.buttons_of("shipped-engine", SystemId::Nes, &library);
        assert!(of_the_image.is_some());
        let runs = |engines: &InUse| {
            let engines = engines.get();
            engines
                .for_system(SystemId::Gba)
                .map(|engine| engine.id().to_owned())
        };
        assert_eq!(runs(&engines).as_deref(), Some("a-runner"));

        let choice = (SystemId::Gba, "b-runner".to_owned());
        settings.engine_choices.extend([choice]);
        engines.follow(Wanted::by(&settings), &library, |_| {});
        assert_eq!(runs(&engines).as_deref(), Some("b-runner"));
        let places = |engines: &InUse, id| engines.buttons_of(id, SystemId::Gba, &library);
        let first = places(&engines, "a-runner").ok_or("it places its buttons")?;
        assert_ne!(places(&engines, "b-runner"), Some(first.clone()));
        engines.follow(Wanted::default(), &library, |_| {});
        assert_eq!(runs(&engines), None);
        assert_eq!(
            places(&engines, "a-runner"),
            Some(first),
            "its game is open"
        );
        engines.follow(Wanted::by(&settings), &library, |_| {});
        let mut games = crate::library::Library::default();
        games.set_systems(Systems::of(&engines.get()));
        let shared = games.shared_systems().iter();
        let shared: Vec<_> = shared
            .map(|it| {
                (
                    it.system,
                    it.engines.iter().map(Runner::player_id).collect(),
                )
            })
            .collect::<Vec<(_, Vec<_>)>>();
        let both = vec![Some("a-runner"), Some("b-runner")];
        assert_eq!(shared, [(SystemId::Gba, both)]);
        Ok(())
    }

    #[test]
    fn the_player_s_engines_are_in_use_in_developer_mode() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let library = library(dir.path())?;
        installed(&library)?;
        let engines = InUse::load(Engines::default(), Wanted::default(), &library);
        assert!(declared(&engines).is_empty());

        let everywhere = engines.clone();
        engines.follow(developer_mode(), &library, |_| {});
        assert_eq!(declared(&everywhere), ["exa"]);
        let mut games = crate::library::Library::default();
        games.set_systems(Systems::of(&engines.get()));
        assert_eq!(games.platform_name("x-example".parse()?), "Example System");
        assert_eq!(
            games.platform_name(SystemId::Gba),
            "",
            "BathynomOS names it"
        );
        let none = InUse::load(Engines::default(), Wanted::default(), &library);
        games.follow_installed(&Systems::of(&none.get()));
        assert!(games.installed_engines().is_empty());
        assert_eq!(
            games.platform_name("x-example".parse()?),
            "Example System",
            "until the open game ends"
        );
        engines.leave_out(Some("example-runner"), &library, |_| {});
        assert!(declared(&everywhere).is_empty(), "it is being removed");
        engines.leave_out(None, &library, |_| {});
        assert_eq!(declared(&everywhere), ["exa"], "it was not removed");
        engines.follow(Wanted::default(), &library, |_| {});
        assert!(declared(&everywhere).is_empty());
        Ok(())
    }
}
