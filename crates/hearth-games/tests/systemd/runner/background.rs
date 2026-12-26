//! An app that goes on behind a game, run by the installed `hearth-native`.

use std::fs;
use std::future;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hearth_games::{
    App, Engine, Engines, Game, GameEvent, GameId, GameState, Launch, MediaOrder, MediaState,
    MediaStatus, PausedSave, PictureSettings, Recovered, SystemId,
};

use super::native::install;
use super::windows::{ENGINES_DIR, START_LIMIT};
use super::{Outcome, Run, fail, next_event, program_settings, within};
use crate::player::HEARD;

impl Run {
    pub(super) async fn app_behind_a_game(&mut self) {
        let outcome = self.behind().await;
        self.record("app-behind-a-game", outcome);
        self.clean_up();
    }

    async fn behind(&mut self) -> Outcome {
        let engines = Engines::load(Path::new(ENGINES_DIR)).map_err(fail)?;
        let engine = engines
            .for_system(SystemId::Native)
            .ok_or("no engine for native programs")?;
        let (app, heard) = self.start_player(engine, "player").await?;
        let game = self.start(&[]).await.map_err(fail)?;
        for busy in [
            self.start_player(engine, "other-player").await.map(drop),
            self.start(&[]).await.map(drop).map_err(fail),
        ] {
            match busy {
                Err(error) if error.contains("is still loaded") => {}
                other => return Err(format!("one more beside them gave {other:?}")),
            }
        }

        let media = app.media().ok_or("the app has no music")?;
        let mut events = Box::pin(app.events().await.map_err(fail)?);
        let playing = MediaStatus {
            controllable: true,
            state: MediaState::Playing,
            title: "A song".to_owned(),
            ..MediaStatus::default()
        };
        while next_event(&mut events).await? != GameEvent::Media(playing.clone()) {}

        self.expect_memory(&app, "memory.max", "1073741824").await?;
        self.expect_memory(&app, "memory.high", "max").await?;
        if !media.set_in_front(false).await.map_err(fail)? {
            return Err("the app did not go behind".to_owned());
        }
        wait_heard(&heard, "background, 0 devices").await?;
        self.expect_memory(&app, "memory.high", "536870912").await?;
        self.pause_with(&game, PausedSave::Written).await?;
        self.expect_state(&app, GameState::Running).await?;
        if !media.order(MediaOrder::Next).await.map_err(fail)? {
            return Err("the app was not told of the order".to_owned());
        }
        wait_heard(&heard, "media next, 0 devices").await?;

        // As a shell that starts again.
        let mut recovered = self.games.recover().await.map_err(fail)?;
        recovered.sort_by_key(|found| matches!(found, Recovered::Paused(..)));
        let [
            Recovered::Running(found_app),
            Recovered::Paused(found_game, _),
        ] = recovered.as_slice()
        else {
            return Err(format!("recovered {recovered:?}"));
        };
        let media = found_app.media().ok_or("the recovered app has no music")?;
        if found_game.background() {
            return Err(format!("recovered {recovered:?}"));
        }
        let mut events = Box::pin(found_app.events().await.map_err(fail)?);
        while next_event(&mut events).await? != GameEvent::Media(playing.clone()) {}

        // It is told so only if its engine still has it behind.
        if !media.set_in_front(true).await.map_err(fail)? {
            return Err("the app did not come back".to_owned());
        }
        wait_heard(&heard, "foreground, ").await?;
        self.expect_memory(&app, "memory.high", "max").await?;
        within(START_LIMIT, found_app.stop()).await?.map_err(fail)?;
        self.expect_state(&game, GameState::Frozen).await?;
        within(START_LIMIT, found_game.stop())
            .await?
            .map_err(fail)?;
        // The units are kept until each of their handles has read how they ended.
        for handle in [&app, &game] {
            handle.ended().await.map_err(fail)?;
        }
        self.no_unit_left()
    }

    async fn expect_memory(&self, app: &Game, file: &str, expected: &str) -> Outcome {
        let group = self.control_group(app.unit()).await?;
        let bound = fs::read_to_string(group.join(file)).map_err(fail)?;
        if bound.trim() != expected {
            return Err(format!("{file} is {}, expected {expected}", bound.trim()));
        }
        Ok(())
    }

    /// Installs this program as an app in the directory `name` and starts it: the app, and the
    /// file of what it is told.
    async fn start_player(&self, engine: &Engine, name: &str) -> Result<(Game, PathBuf), String> {
        let content_dir = self.root.join(name);
        let save_dir = self.root.join(format!("{name}-save"));
        let recipe = content_dir.join("recipe.toml");
        let prepare = || -> std::io::Result<()> {
            install(&content_dir, "#!/bin/sh\nexec ./checks player\n")?;
            fs::copy(&self.exe, content_dir.join("content/program/checks"))?;
            fs::write(
                &recipe,
                include_str!("native/recipe.toml")
                    .replace("format = 1", "format = 2")
                    .replace("type = \"game\"", "type = \"app\"\nbackground = true"),
            )?;
            fs::create_dir_all(&save_dir)
        };
        prepare().map_err(fail)?;
        let launch = Launch {
            engine,
            system: SystemId::Native,
            game: GameId::of_file(&recipe).map_err(fail)?,
            profile: self.profile,
            content: &recipe,
            content_dir: Some(&content_dir),
            installed: false,
            save_dir: &save_dir,
            picture: PictureSettings::default(),
            vibration: true,
            gpu: None,
            gpu_power: None,
            vulkan: None,
            program: &program_settings(),
            network: false,
            app: Some(App { drives: false }),
            background: true,
        };
        let start = self.games.start(launch, future::pending());
        let app = within(START_LIMIT, start).await?.map_err(fail)?;
        Ok((app, save_dir.join("home").join(HEARD)))
    }
}

/// Waits until a line of the file `heard` starts with `line`.
async fn wait_heard(heard: &Path, line: &str) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let lines = fs::read_to_string(heard).unwrap_or_default();
        if lines.lines().any(|told| told.starts_with(line)) {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!("the app was not told {line:?} but {lines:?}"));
        }
        async_io::Timer::after(Duration::from_millis(50)).await;
    }
}
