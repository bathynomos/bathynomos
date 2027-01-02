//! The power of the console while a game needs little of it
//! ([ADR 0121](../../../docs/adr/0121-little-power-for-light-games.md)), through
//! power-profiles-daemon.

use async_channel::Receiver;
use tracing::{info, warn};
use zbus::{Connection, Proxy};

use bathynomos_system::bus::system;

const SERVICE: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

/// Saves power while the last of `wanted` is true, until the channel closes.
pub async fn save(wanted: Receiver<bool>) {
    save_on(system, wanted).await;
}

/// Saves power through the bus that `connect` reaches.
async fn save_on(connect: impl AsyncFn() -> zbus::Result<Connection>, wanted: Receiver<bool>) {
    // The daemon ends a hold with the connection that asked for it, so that a shell that
    // crashes leaves none behind.
    let mut holding: Option<Connection> = None;
    while let Ok(wanted) = wanted.recv().await {
        if !wanted {
            if let Some(bus) = holding.take() {
                match bus.close().await {
                    Ok(()) => info!("the console has its full power again"),
                    Err(error) => warn!(%error, "cannot end the saving of power in order"),
                }
            }
        } else if holding.is_none() {
            match hold(&connect).await {
                Ok(bus) => {
                    info!("the console saves power");
                    holding = Some(bus);
                }
                // The image has no daemon where it would have nothing to set.
                Err(error) => info!(%error, "the console cannot save power"),
            }
        }
    }
}

async fn hold(connect: &impl AsyncFn() -> zbus::Result<Connection>) -> zbus::Result<Connection> {
    let bus = connect().await?;
    let daemon = Proxy::new(&bus, SERVICE, PATH, SERVICE).await?;
    let _cookie: u32 = daemon
        .call(
            "HoldProfile",
            &(
                "power-saver",
                "The game needs little power",
                "bathynomos-shell",
            ),
        )
        .await?;
    Ok(bus)
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::thread;
    use std::time::{Duration, Instant};

    use async_io::block_on;
    use bathynomos_test_inputplumber::{FakePowerProfiles, SystemBus};
    use zbus::connection::Builder;

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(10);

    fn wait_for(daemon: &FakePowerProfiles, profiles: &[&str]) -> Result<(), Box<dyn Error>> {
        let limit = Instant::now() + TIMEOUT;
        while daemon.held()? != profiles {
            if Instant::now() > limit {
                return Err(format!("held {:?}, not {profiles:?}", daemon.held()?).into());
            }
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    #[test]
    fn power_is_saved_for_as_long_as_it_is_wanted() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        let address = bus.address().to_owned();
        let (wants, wanted) = async_channel::unbounded();
        thread::spawn(move || {
            let connect = async || Builder::address(address.as_str()).build().await;
            block_on(save_on(connect, wanted));
        });
        // Nobody answers yet.
        wants.send_blocking(true)?;
        wants.send_blocking(false)?;
        let daemon = FakePowerProfiles::start(&bus)?;
        for _ in 0..2 {
            wants.send_blocking(true)?;
            wants.send_blocking(true)?;
            wait_for(&daemon, &["power-saver"])?;
            wants.send_blocking(false)?;
            wait_for(&daemon, &[])?;
        }
        wants.send_blocking(true)?;
        wait_for(&daemon, &["power-saver"])?;
        drop(wants);
        wait_for(&daemon, &[])
    }
}
