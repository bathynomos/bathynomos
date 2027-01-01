//! Engines that the player brought and that have a network, started behind the
//! installed `bathynomos-engine-init`.

use std::collections::HashMap;
use std::fs::{self, Permissions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use std::{env, thread};

use bathynomos_games::{ENGINE_MANIFEST, Engines, PausedSave, PlayerEngineDirs, PlayerEngines};

use super::windows::wait_for;
use super::{Outcome, Run, engines_cache_dir, fail, finds_all};

/// The id of the engine that knows nothing of BathynomOS.
pub(super) const ENGINE_ID: &str = "online";

/// The id of the one that serves `org.bathynomos.Game1`, which is the probe.
pub(super) const COOPERATIVE_ID: &str = "online-probe";

/// Time an engine has to ask for its network.
const ASK_LIMIT: Duration = Duration::from_secs(5);

/// What joins the networks.
enum Service {
    /// The console's own.
    Installed,
    /// A stand-in, which only says that the network is joined, and gives the connections.
    StandIn(Receiver<UnixStream>),
}

impl Service {
    fn stand_in() -> Result<Self, String> {
        let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR unset")?;
        let socket = PathBuf::from(runtime).join("bathynomos-app-network");
        let listener =
            UnixListener::bind(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
        let (sender, connections) = mpsc::channel();
        thread::spawn(move || {
            for mut connection in listener.incoming().flatten() {
                if connection.write_all(b"1").is_ok() && sender.send(connection).is_err() {
                    break;
                }
            }
        });
        Ok(Self::StandIn(connections))
    }

    /// The connection of the engine that has just started, if this one can tell.
    fn connection(&self) -> Result<Option<UnixStream>, String> {
        let Self::StandIn(connections) = self else {
            return Ok(None);
        };
        let connection = connections.recv_timeout(ASK_LIMIT).map_err(fail)?;
        connection.set_nonblocking(true).map_err(fail)?;
        Ok(Some(connection))
    }
}

/// Checks that a network, if `connection` tells of it, still `lasts` or has ended.
fn check_connection(connection: Option<&UnixStream>, lasts: bool) -> Outcome {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    match connection.read(&mut [0]) {
        Err(error) if error.kind() == ErrorKind::WouldBlock && lasts => Ok(()),
        Ok(0) if !lasts => Ok(()),
        other => Err(format!("the connection of the network gives {other:?}")),
    }
}

impl Run {
    /// `on_image` has the console join the networks, and checks that it does.
    pub(super) async fn engines_with_network(&mut self, on_image: bool) {
        let prepared = self.install_engines_with_network().and_then(|engines| {
            let service = match on_image {
                true => Service::Installed,
                false => Service::stand_in()?,
            };
            Ok((engines, service))
        });
        let (engines, service) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.record("network-engine", Err(error));
                return self.block(&["network-engine-control"]);
            }
        };
        let opaque = self.opaque_with_network(&engines, &service).await;
        self.record("network-engine", opaque);
        self.clean_up();
        let cooperative = self.cooperative_with_network(&engines, &service).await;
        self.record("network-engine-control", cooperative);
        self.clean_up();
    }

    /// Plays on the engine that knows nothing of BathynomOS, which says what is wrong around it.
    async fn opaque_with_network(&self, engines: &Engines, service: &Service) -> Outcome {
        let (game, save_dir) = self
            .start_player_engine(&self.games, engines, "x-online", "play")
            .await?;
        let connection = service.connection()?;
        finds_all(&save_dir.join("faults")).await?;
        if connection.is_none() {
            let interfaces = fs::read_to_string(save_dir.join("interfaces")).map_err(fail)?;
            if interfaces.lines().all(|interface| interface == "lo") {
                return Err("its network leads nowhere".to_owned());
            }
        }
        let played = save_dir.join("played");
        wait_for(&played).await?;
        self.freeze_and_resume(&game, &played, PausedSave::Unanswered)
            .await?;
        check_connection(connection.as_ref(), true)?;
        self.stop_normally(&game).await?;
        if !save_dir.join("told").exists() {
            return Err("the program was not told to end".to_owned());
        }
        check_connection(connection.as_ref(), false)
    }

    /// Plays on the one that answers the shell, from behind the init.
    async fn cooperative_with_network(&self, engines: &Engines, service: &Service) -> Outcome {
        let (game, _) = self
            .start_player_engine(&self.games, engines, "x-online-probe", "play")
            .await?;
        let connection = service.connection()?;
        self.pause_with(&game, PausedSave::Written).await?;
        game.resume(None).await.map_err(fail)?;
        check_connection(connection.as_ref(), true)?;
        self.stop_normally(&game).await?;
        check_connection(connection.as_ref(), false)
    }

    fn install_engines_with_network(&self) -> Result<Engines, String> {
        let dirs = PlayerEngineDirs {
            engines: self.root.join("online-engines"),
            data: self.root.join("online-engine-data"),
        };
        let cache = engines_cache_dir().join(COOPERATIVE_ID);
        let probe = include_str!("network/probe.toml").replace("@CACHE@", &cache.to_string_lossy());
        let script = include_str!("network/run.sh");
        let install = || -> std::io::Result<()> {
            for (id, manifest) in [
                (ENGINE_ID, include_str!("network/engine.toml")),
                (COOPERATIVE_ID, probe.as_str()),
            ] {
                let program = dirs.engines.join(id).join("bin/run");
                fs::create_dir_all(dirs.engines.join(id).join("bin"))?;
                fs::write(dirs.engines.join(id).join(ENGINE_MANIFEST), manifest)?;
                match id {
                    ENGINE_ID => fs::write(&program, script)?,
                    _ => fs::copy(&self.exe, &program).map(drop)?,
                }
                fs::set_permissions(&program, Permissions::from_mode(0o755))?;
            }
            Ok(())
        };
        install().map_err(fail)?;
        let shipped = Engines::default();
        let player =
            PlayerEngines::load(&dirs, &shipped, &[], HashMap::new(), None).map_err(fail)?;
        Ok(shipped.with_player_engines(player))
    }
}
