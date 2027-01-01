//! Safe bindings to `rcheevos`, the library that evaluates achievements, tells the games that
//! RetroAchievements knows, and says how to talk to it
//! ([ADR 0090](../../../docs/adr/0090-achievements.md)).

mod digest;
mod memory;
mod runtime;
pub mod service;

pub use digest::digest;
pub use memory::{Block, Console, Memory, MemoryMap};
pub use runtime::{Measured, NotUnderstood, Runtime};
