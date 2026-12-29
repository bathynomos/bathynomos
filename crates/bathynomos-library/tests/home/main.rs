//! Two consoles that share players, saves and games through the trait that the program on the
//! network calls, without a network: what one gives is what the other takes.

mod console;
mod devices;
mod games;
#[path = "../installer/mod.rs"]
mod installer;
#[path = "../image/iso.rs"]
mod iso;
mod players;
#[path = "../program/mod.rs"]
mod program;
mod saves;
mod stolen;

use console::TestResult;
