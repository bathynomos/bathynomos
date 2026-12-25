//! Test support: an engine that draws its game, as its unit runs it, on the
//! real `hearth-compositor` headless engine and a private PipeWire graph, with
//! the shell's side of the protocols and a client of `org.hearth.Game1`.

pub mod game_client;
pub mod harness;
pub mod shell;
