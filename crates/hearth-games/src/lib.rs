//! Game lifecycle for Hearth's shell.
//!
//! Engines are described by manifests; each game runs in a transient user unit started
//! through the systemd D-Bus API, sandboxed and reached through `org.hearth.Game1`, as
//! `protocols/engine-manifest.md` specifies. The unit is the only record of a running game,
//! so a restarted shell recovers it with [`Games::recover`].
//!
//! The API is async and executor-agnostic.

mod buttons;
mod control;
mod fetch;
mod games;
mod installation;
mod lines;
mod manifest;
mod page;
mod requirements;
mod security_context;
mod store;
mod systemd;
mod unit;

pub use buttons::{
    ButtonLayout, ButtonMarks, ButtonPlaces, ButtonsError, ConsoleButtons, ControllerHints,
    GameButton, Position, SeenButtons,
};
pub use control::{DiscDrive, SaveError, Speed};
pub use fetch::Fetch;
pub use games::{
    App, Error, Game, GameEvent, GameSettings, GameState, Games, Launch, PausedSave, Recovered,
    Result, StoreStart,
};
pub use hearth_id::{
    GameId, InvalidGameId, InvalidProfileId, ProfileId, TITLE_LIMIT, is_bidi_format, is_storable,
};
pub use installation::{Installation, OpenInstaller, Packed, Preparation, Unpacking};
pub use manifest::{
    ENGINES_DIR, Engine, Engines, InstallerKind, ManifestError, Picture, PictureSettings,
    ProgramSettings, RefusedManifest, SaveMedium, Surround, SystemId, SystemSaves, UnknownSystem,
};
pub use page::{OpenPage, PageOutcome};
pub use security_context::SecurityContextError;
pub use store::{Pace, StoreRequest};
pub use unit::{DRIVES_DIR, Exit, PROOF, Termination, UnitName};
