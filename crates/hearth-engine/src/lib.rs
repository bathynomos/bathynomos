//! What Hearth's engines share (`protocols/engine-manifest.md`): the control
//! interfaces `org.hearth.Game1` and `org.hearth.Media1`, the settings they
//! carry, the duties of the main process of a game unit, their side of
//! `hearth_game_v1`, and the size at which a game is drawn.

pub mod cache;
pub mod control;
mod discs;
pub mod game_protocol;
pub mod levels;
pub mod media;
mod save_error;
mod settings;
pub mod unit;

pub use discs::DiscStatus;
pub use save_error::SaveError;
pub use settings::{
    ButtonLabels, ConfirmButton, ControllerHints, Picture, PictureSettings, Surround,
};
