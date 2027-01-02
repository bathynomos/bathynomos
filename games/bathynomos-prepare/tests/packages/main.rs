//! The preparation tool on games that the tests write.

#[cfg(target_os = "linux")]
mod console;
mod identity;
mod pack;
mod player;
mod plugin;
mod search;
