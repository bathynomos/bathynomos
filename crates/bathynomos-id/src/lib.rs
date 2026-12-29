//! What identifies a game, its system and a profile on every device of a home, and what a
//! file of either may be called.
//!
//! These are apart from `bathynomos-games`, which starts games, for the programs that only
//! store or pass on what a console made, or prepare games for it.

mod game;
mod installer;
mod names;
mod profile;
mod system;

pub use game::{DISC_LIMIT, GameId, InvalidGameId};
pub use installer::InstallerKind;
pub use names::{TITLE_LIMIT, is_bidi_format, is_storable};
pub use profile::{InvalidProfileId, ProfileId};
pub use system::{DeclaredSystem, SystemId, UnknownSystem};
