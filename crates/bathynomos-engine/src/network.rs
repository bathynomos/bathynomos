//! The network of a game unit that has one: `bathynomos-app-network` joins the
//! unit's own to the console's
//! ([ADR 0083](../../../docs/adr/0083-the-network-of-a-program.md)).

use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context as _;

/// Time the network has to be ready. After it, the engine starts without one.
const PATIENCE: Duration = Duration::from_secs(5);

/// Joins the network, for as long as the connection is open. `None`, with the
/// reason in the journal, when that fails: the engine then goes on without one.
/// To be called before the engine enters a user namespace of its own, since the
/// network belongs to the unit's.
pub fn join() -> Option<UnixStream> {
    connect()
        .inspect_err(|error| tracing::error!("no network: {error:#}"))
        .ok()
}

/// The socket of the service.
pub fn socket() -> anyhow::Result<PathBuf> {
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
