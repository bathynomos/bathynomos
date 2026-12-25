//! The program of a store, run by the installed `hearth-native`.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::{Stream, StreamExt as _, stream};
use hearth_games::{Engine, Engines, Error, Pace, StoreRequest, SystemId};

use super::native::install;
use super::windows::ENGINES_DIR;
use super::{Outcome, Run, fail, within};

const RECIPE: &str = include_str!("store/recipe.toml");
const PROGRAM: &str = include_str!("store/program.sh");

/// More than a request takes, start and end included.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long a frozen program has to say nothing.
const SILENCE: Duration = Duration::from_millis(500);

const LOOK_INTERVAL: Duration = Duration::from_millis(20);

struct Store {
    engine: Engine,
    content_dir: PathBuf,
    state_dir: PathBuf,
    request_dir: PathBuf,
}

impl Run {
    pub(super) async fn stores(&mut self) {
        match self.store() {
            Ok(store) => {
                let outcome = self.answered(&store).await;
                self.record("store-answer", outcome);
                let outcome = self.paced(&store).await;
                self.record("store-freeze", outcome);
                let outcome = self.flooded(&store).await;
                self.record("store-flood", outcome);
                let outcome = self.wordy(&store).await;
                self.record("store-long-answer", outcome);
            }
            Err(error) => {
                self.record("store-answer", Err(error));
                self.block(&["store-freeze", "store-flood", "store-long-answer"]);
            }
        }
        self.clean_up();
    }

    fn store(&self) -> Result<Store, String> {
        let engines = Engines::load(Path::new(ENGINES_DIR)).map_err(fail)?;
        let engine = engines
            .for_system(SystemId::Native)
            .filter(|engine| engine.runs_stores())
            .ok_or_else(|| format!("no engine for stores in {ENGINES_DIR}"))?;
        let root = self.root.join("store");
        let store = Store {
            engine: engine.clone(),
            content_dir: root.join("installed"),
            state_dir: root.join("state"),
            request_dir: root.join("request"),
        };
        install(&store.content_dir, RECIPE, PROGRAM).map_err(fail)?;
        for directory in [&store.state_dir, &store.request_dir] {
            fs::create_dir_all(directory).map_err(fail)?;
        }
        Ok(store)
    }

    /// Asks `text`, and gives each line of the answer to `answered`.
    async fn ask(
        &self,
        store: &Store,
        text: &str,
        answered: impl FnMut(&[u8]),
        pace: impl Stream<Item = Pace>,
    ) -> Result<Result<(), Error>, String> {
        let request = StoreRequest {
            engine: &store.engine,
            content: &store.content_dir.join("recipe.toml"),
            content_dir: &store.content_dir,
            state_dir: &store.state_dir,
            request_dir: &store.request_dir,
            text: text.as_bytes(),
        };
        within(PATIENCE, self.games.ask_store(request, answered, pace)).await
    }

    /// Asks twice: the program tells what is wrong around it, and what it kept.
    async fn answered(&self, store: &Store) -> Outcome {
        let long = "x".repeat(200_000);
        for kept in ["0", "1"] {
            let mut lines = Vec::new();
            let text = format!("look {} {long}", store.content_dir.display());
            let answered = |line: &[u8]| lines.push(String::from_utf8_lossy(line).into_owned());
            self.ask(store, &text, answered, stream::empty())
                .await?
                .map_err(fail)?;
            let expected = [format!("read {}", text.len()), format!("kept {kept}")];
            if lines != expected {
                return Err(format!("it answered {lines:?}"));
            }
        }
        let brought = fs::read_to_string(store.request_dir.join("brought")).map_err(fail)?;
        if brought != "game\n" {
            return Err(format!("it brought {brought:?}"));
        }
        self.no_unit_left()
    }

    /// Freezes a program that says something again and again, thaws it, and stops it once it
    /// is frozen again.
    async fn paced(&self, store: &Store) -> Outcome {
        let heard = Cell::new(0);
        let speaks = async || {
            let before = heard.get();
            while heard.get() == before {
                async_io::Timer::after(LOOK_INTERVAL).await;
            }
        };
        let is_silent = Cell::new(false);
        let pace =
            stream::unfold(0, |step| async move { Some((step, step + 1)) }).then(async |step| {
                match step {
                    0 => {
                        speaks().await;
                        Pace::Freeze
                    }
                    1 => {
                        // What it had said before is still read.
                        async_io::Timer::after(SILENCE).await;
                        let before = heard.get();
                        async_io::Timer::after(SILENCE).await;
                        is_silent.set(heard.get() == before);
                        Pace::Run
                    }
                    2 => {
                        speaks().await;
                        Pace::Freeze
                    }
                    _ => {
                        async_io::Timer::after(SILENCE).await;
                        Pace::Stop
                    }
                }
            });
        let answered = |_: &[u8]| heard.set(heard.get() + 1);
        match self.ask(store, "count", answered, pace).await? {
            Err(Error::Cancelled) if is_silent.get() => self.no_unit_left(),
            Err(Error::Cancelled) => Err("it speaks while it is frozen".to_owned()),
            other => Err(format!("a stop gave {other:?}")),
        }
    }

    /// Stops a program that speaks without a pause.
    async fn flooded(&self, store: &Store) -> Outcome {
        let pace = stream::once(async {
            async_io::Timer::after(SILENCE).await;
            Pace::Stop
        });
        match self.ask(store, "flood", |_| {}, pace).await? {
            Err(Error::Cancelled) => self.no_unit_left(),
            other => Err(format!("a stop gave {other:?}")),
        }
    }

    async fn wordy(&self, store: &Store) -> Outcome {
        match self.ask(store, "endless", |_| {}, stream::empty()).await? {
            Err(Error::LongAnswer) => self.no_unit_left(),
            other => Err(format!("an endless line gave {other:?}")),
        }
    }
}
