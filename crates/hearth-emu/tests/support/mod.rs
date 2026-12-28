//! What the level 2 and cores test targets share: the real `hearth-compositor`
//! headless engine, a private PipeWire graph, the shell's side of the
//! protocols and a client of `org.hearth.Game1`, around the real `hearth-emu`.

pub mod game_client;
pub mod harness;
#[allow(dead_code, reason = "only the cores targets play on kept saves")]
pub mod kept;
pub mod shell;
