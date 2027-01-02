//! The power of the console while a game needs little of it
//! ([ADR 0122](../../../docs/adr/0122-little-power-for-light-games.md)), through
//! power-profiles-daemon.

use std::pin::pin;
use std::time::Duration;

use async_channel::Receiver;
use async_io::Timer;
use futures_util::StreamExt;
use futures_util::future::{self, Either};
use tracing::{info, warn};
use zbus::proxy::{OwnerChangedStream, SignalStream};
use zbus::{Connection, Proxy};

use bathynomos_system::bus::system;

const SERVICE: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

/// The wait before a daemon that failed is asked again. It doubles each time, up to a limit.
const ASK_AGAIN: Duration = Duration::from_secs(10);
const LONGEST_DELAY: Duration = Duration::from_mins(10);

/// Saves power while the last of `wanted` is true, until the channel closes.
pub async fn save(wanted: Receiver<bool>) {
    save_on(system, wanted, ASK_AGAIN).await;
}

/// What ends a wait.
enum Next {
    Wanted(bool),
    /// The channel closed.
    Closed,
    /// The profile is no longer held, or is to be asked for again.
    Again,
}

/// Saves power through the bus that `connect` reaches.
async fn save_on(
    connect: impl AsyncFn() -> zbus::Result<Connection>,
    wanted: Receiver<bool>,
    ask_again: Duration,
) {
    let mut wants = false;
    let mut delay = ask_again;
    loop {
        let next = if wants {
            save_once(&connect, &wanted, delay).await
        } else {
            next_wish(&wanted).await
        };
        match next {
            Next::Wanted(wish) => {
                wants = wish;
                delay = ask_again;
            }
            Next::Again => delay = (delay * 2).min(LONGEST_DELAY),
            Next::Closed => return,
        }
    }
}

/// Holds the profile until that is no longer wanted. Once it cannot be, or is lost, waits for
/// `delay` before it is asked for again.
async fn save_once(
    connect: &impl AsyncFn() -> zbus::Result<Connection>,
    wanted: &Receiver<bool>,
    delay: Duration,
) -> Next {
    match Hold::take(connect).await {
        Ok(mut hold) => {
            info!("the console saves power");
            let next = loop {
                match either(next_wish(wanted), hold.lost()).await {
                    Next::Wanted(true) => {}
                    next => break next,
                }
            };
            hold.end().await;
            if !matches!(next, Next::Again) {
                info!("the console has its full power again");
                return next;
            }
            warn!("the console no longer saves power: its daemon dropped the request");
        }
        // The image has no daemon where it would have nothing to set.
        Err(error) if is_absent(&error) => {
            info!("the console has no daemon that saves power");
            return next_wish(wanted).await;
        }
        Err(error) => warn!(%error, "the console cannot save power"),
    }
    either(next_wish(wanted), after(delay)).await
}

async fn next_wish(wanted: &Receiver<bool>) -> Next {
    wanted.recv().await.map_or(Next::Closed, Next::Wanted)
}

async fn after(delay: Duration) -> Next {
    Timer::after(delay).await;
    Next::Again
}

async fn either(one: impl Future<Output = Next>, other: impl Future<Output = Next>) -> Next {
    match future::select(pin!(one), pin!(other)).await {
        Either::Left((next, _)) | Either::Right((next, _)) => next,
    }
}

fn is_absent(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::MethodError(name, ..)
        if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown")
}

/// The profile that saves power, held by a connection of its own: the daemon ends a hold with
/// the connection that asked for it, so a shell that crashes leaves none behind.
struct Hold {
    bus: Connection,
    owners: OwnerChangedStream<'static>,
    releases: SignalStream<'static>,
}

impl Hold {
    async fn take(connect: &impl AsyncFn() -> zbus::Result<Connection>) -> zbus::Result<Hold> {
        let bus = connect().await?;
        let daemon = Proxy::new(&bus, SERVICE, PATH, SERVICE).await?;
        let owners = daemon.receive_owner_changed().await?;
        let releases = daemon.receive_signal("ProfileReleased").await?;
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
        Ok(Hold {
            bus,
            owners,
            releases,
        })
    }

    /// Returns once the daemon is gone, or has let go of the profile by itself.
    async fn lost(&mut self) -> Next {
        let gone = async {
            while let Some(Some(_)) = self.owners.next().await {}
            Next::Again
        };
        let released = async {
            self.releases.next().await;
            Next::Again
        };
        either(gone, released).await
    }

    async fn end(self) {
        let Hold {
            bus,
            owners,
            releases,
        } = self;
        drop((owners, releases));
        if let Err(error) = bus.close().await {
            warn!(%error, "cannot end the saving of power in order");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::thread;
    use std::time::Instant;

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
            block_on(save_on(connect, wanted, Duration::from_millis(50)));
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
        // The daemon crashes, and comes back without its holds.
        drop(daemon);
        let daemon = FakePowerProfiles::start(&bus)?;
        wait_for(&daemon, &["power-saver"])?;
        daemon.release()?;
        wait_for(&daemon, &["power-saver"])?;
        drop(wants);
        wait_for(&daemon, &[])
    }
}
