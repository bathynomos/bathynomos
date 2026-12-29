//! The network of a program that has one, which its engine joins.

use std::path::Path;

use bathynomos_engine::network;
pub use bathynomos_engine::network::join;

use crate::layers::Mounts;

/// Covers the socket of the service, through which a program could have networks
/// that it makes joined too. To be called in the namespace of [`enter`], whose
/// mounts a program cannot undo.
///
/// [`enter`]: crate::namespace::enter
pub fn hide(mounts: &mut Mounts) -> anyhow::Result<()> {
    mounts.bind(Path::new("/dev/null"), &network::socket()?)
}
