//! The network of a program that has one: `bathynomos-app-network` joins the unit's
//! own to the console's
//! ([ADR 0083](../../../docs/adr/0083-the-network-of-a-program.md)).

use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context as _;

use crate::layers::Mounts;

/// Time the network has to be ready. After it, the program starts without one.
const PATIENCE: Duration = Duration::from_secs(5);

/// Joins the network, for as long as the connection is open. `None`, with the
/// reason in the journal, when that fails: the program then starts without one.
/// To be called before the engine enters a user namespace of its own, since the
/// network belongs to the unit's.
pub fn join() -> Option<UnixStream> {
    connect()
        .inspect_err(|error| tracing::error!("no network: {error:#}"))
        .ok()
}

/// Covers the socket of the service, through which a program could have networks
/// that it makes joined too. To be called in the namespace of [`enter`], whose
/// mounts a program cannot undo.
///
/// [`enter`]: crate::namespace::enter
pub fn hide(mounts: &mut Mounts) -> anyhow::Result<()> {
    mounts.bind(Path::new("/dev/null"), &socket()?)
}

fn socket() -> anyhow::Result<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    Ok(PathBuf::from(runtime).join("bathynomos-app-network"))
}

fn connect() -> anyhow::Result<UnixStream> {
    let mut service =
        UnixStream::connect(socket()?).context("cannot connect to bathynomos-app-network")?;
    service
        .set_read_timeout(Some(PATIENCE))
        .context("cannot limit the wait for the network")?;
    service
        .read_exact(&mut [0])
        .context("bathynomos-app-network did not join the network")?;
    Ok(service)
}
