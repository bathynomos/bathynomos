//! The repositories from which a player installs plugins of the preparation tool.
//!
//! A repository is a folder on the web, or a release of a GitHub repository, which may be
//! private. It holds the archives of its plugins and [`INDEX`], the list of them
//! (`protocols/plugin-index.md`).
//!
//! The API is blocking.

mod address;
mod client;
mod index;

pub use address::{Address, WrongAddress};
pub use client::{Client, Error, Result};
pub use index::{INDEX, Index, IndexError, Listed};
