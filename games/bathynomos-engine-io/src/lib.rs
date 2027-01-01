//! What an engine that draws and plays its game itself has of the console: a
//! fullscreen window for each screen of the game, one stream of sound, and the
//! controllers in the order of the players.

pub mod audio;
pub mod egl;
pub mod input;
pub mod screen;
pub mod wayland;
pub mod window;
