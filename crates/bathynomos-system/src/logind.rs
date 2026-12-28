//! logind's manager, and a sleep from its request to the wake.

use std::{fs, io};

use futures_util::StreamExt;
use tracing::debug;
use zbus::Connection;
use zbus::proxy::CacheProperties;

pub const DESTINATION: &str = "org.freedesktop.login1";
pub const PATH: &str = "/org/freedesktop/login1";
pub const MANAGER: &str = "org.freedesktop.login1.Manager";

/// logind's manager, its properties read anew each time: it tells of no
/// change to some.
pub async fn manager(bus: &Connection) -> zbus::Result<zbus::Proxy<'static>> {
    zbus::proxy::Builder::new(bus)
        .destination(DESTINATION)
        .path(PATH)
        .interface(MANAGER)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// Whether the console can sleep, now or once a write that blocks sleep ends
/// (`docs/design/lifecycle.md`, "Availability").
pub async fn can_sleep(bus: &Connection) -> zbus::Result<bool> {
    let reply = bus
        .call_method(Some(DESTINATION), PATH, Some(MANAGER), "CanSuspend", &())
        .await?;
    let answer: String = reply.body().deserialize()?;
    debug!(answer, "CanSuspend");
    Ok(matches!(answer.as_str(), "yes" | "inhibited"))
}

/// Puts the console to sleep, and tells once it is awake again whether it
/// slept: the kernel may have given up.
pub async fn sleep(bus: &Connection) -> zbus::Result<bool> {
    let manager = manager(bus).await?;
    let mut announced = manager.receive_signal("PrepareForSleep").await?;
    let before = sleeps();
    manager.call_method("Suspend", &(false,)).await?;
    while let Some(signal) = announced.next().await {
        let under_way: bool = signal.body().deserialize()?;
        if !under_way {
            return Ok(sleeps() > before);
        }
    }
    Err(io::Error::from(io::ErrorKind::ConnectionReset).into())
}

/// How many times the machine slept since its start; none if the kernel does
/// not count them.
fn sleeps() -> Option<u64> {
    let count = fs::read_to_string("/sys/power/suspend_stats/success").ok()?;
    count.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use async_io::block_on;
    use bathynomos_test_inputplumber::SystemBus;
    use zbus::connection::Builder;
    use zbus::object_server::SignalEmitter;

    use super::*;

    /// logind on a machine whose kernel gives a sleep up at once.
    struct FakeLogind;

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl FakeLogind {
        async fn suspend(
            &self,
            _interactive: bool,
            #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        ) -> zbus::fdo::Result<()> {
            for start in [true, false] {
                Self::prepare_for_sleep(&emitter, start).await?;
            }
            Ok(())
        }

        #[zbus(signal)]
        async fn prepare_for_sleep(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
    }

    #[test]
    fn a_sleep_ends_with_the_wake() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        block_on(async {
            let logind = Builder::address(bus.address()).name(DESTINATION);
            let _logind = logind.serve_at(PATH, FakeLogind).build().await?;
            let client = Builder::address(bus.address()).build().await?;
            assert!(!sleep(&client).await?);
            Ok(())
        })
    }
}
