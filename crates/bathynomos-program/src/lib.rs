//! What BathynomOS's engines for programs share, `bathynomos-pc` and `bathynomos-native`:
//! the layers a program runs over, how it is started, its network, and its life
//! in a game unit (`protocols/engine-manifest.md`). A program draws its own
//! windows, plays its own sound and reads the controllers itself.
//! `bathynomos-engine-init` starts those of the player's engines that have a network
//! in the same way.

pub mod child;
mod exit;
pub mod layers;
pub mod namespace;
pub mod network;
mod session;

pub use exit::{Exit, Failure, StatusContext, exit_code};
pub use session::Session;
