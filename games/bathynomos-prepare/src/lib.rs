//! The preparation tool, on the player's computer: it makes one `.bathynomos` package of a game,
//! with its title and its cover, from the files the player has.
//!
//! It finds games and reads its packages back with `bathynomos-game-files`, the code of the
//! console, so that a package it writes is one that BathynomOS imports. The files of the player
//! are only read, but for a package that takes its own place when the player asks for it.
//! Decisions are recorded in `docs/adr/0091-the-preparation-tool.md`.
//!
//! The API is blocking.

mod copy;
mod cover;
mod identity;
mod names;
mod pack;
mod patch;
pub mod plugin;
mod search;

pub use bathynomos_game_files::interrupt::Interrupt;
pub use bathynomos_game_files::package::PackageError;
pub use bathynomos_game_files::scan::{FileName, FoundGame, Refused};
pub use bathynomos_game_files::title::of_file as title_of_file;
pub use bathynomos_game_files::titles::{Beside, GameNumber, Kind};
pub use bathynomos_id::{GameId, SystemId};
pub use cover::{CoverError, fit_cover};
pub use identity::{Identifier, Identity};
pub use pack::{Order, PackError, Packed, Packer};
pub use patch::{PatchError, Verified};
pub use search::{Found, reason, search, search_files};
