//! The files of a release: what they are called, and their signature by the release keys
//! (ADR 0060). `cargo xtask release pack` makes them.

pub mod arch;
pub mod command;
pub mod disk;
pub mod files;
pub mod sign;
