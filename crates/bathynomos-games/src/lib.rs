//! Game lifecycle for BathynomOS's shell.
//!
//! Engines are described by manifests; each game runs in a transient user unit started
//! through the systemd D-Bus API, sandboxed and reached through `org.bathynomos.Game1`, as
//! `protocols/engine-manifest.md` specifies. The unit is the only record of a running game,
//! so a restarted shell recovers it with [`Games::recover`].
//!
//! The API is async and executor-agnostic.

mod bounded;
mod buttons;
mod control;
mod fetch;
mod games;
mod installation;
mod manifest;
mod player_engine;
mod requirements;
mod retroachievements;
mod security_context;
mod system;
mod systemd;
mod unit;
mod unit_file;
mod words;

pub use bathynomos_id::{
    GameId, InvalidGameId, InvalidProfileId, ProfileId, TITLE_LIMIT, is_bidi_format, is_storable,
};
pub use bounded::read_toml;
pub use buttons::{
    BackButton, BackButtons, ButtonLayout, ButtonMarks, ButtonPlaces, ButtonsError, ConsoleButtons,
    ControllerHints, GameButton, PadButton, Position, SeenButtons,
};
pub use control::{AchievementProgress, DISC_LIMIT, DiscDrive, SaveError, Speed, Unlocked};
pub use fetch::Fetch;
pub use games::{
    App, Error, Game, GameEvent, GameSettings, GameState, Games, Launch, PausedSave, Recovered,
    Result,
};
pub use installation::{Installation, OpenInstaller, Packed, Preparation, Unpacking};
pub use manifest::{
    ENGINES_DIR, Engine, Engines, InstallerKind, ManifestError, Picture, PictureSettings,
    ProgramSettings, RefusedManifest, SaveMedium, Surround, SystemSaves, is_engine_id,
};
pub use player_engine::{
    DeclaredConsole, ENGINE_ID_LIMIT, ENGINE_MANIFEST, PlayerEngine, PlayerEngineDirs,
    PlayerEngineError, PlayerEngines,
};
pub use security_context::SecurityContextError;
pub use system::{DeclaredSystem, SystemId, UnknownSystem};
pub use unit::{DRIVES_DIR, Exit, Termination, UnitName};
pub use words::{Words, WordsError, in_language};
