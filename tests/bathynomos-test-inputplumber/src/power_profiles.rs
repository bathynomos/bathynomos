//! A stand-in for power-profiles-daemon, limited to the profiles that programs hold.

use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context;
use async_io::block_on;
use zbus::connection::{Builder, Connection};
use zbus::fdo::DBusProxy;
use zbus::message::Header;
use zbus::names::{BusName, UniqueName};

use crate::SystemBus;

const BUS_NAME: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

/// A profile, with the program that holds it.
type Hold = (UniqueName<'static>, String);

#[derive(Default)]
struct PowerProfiles {
    holds: Arc<Mutex<Vec<Hold>>>,
}

#[zbus::interface(name = "org.freedesktop.UPower.PowerProfiles")]
impl PowerProfiles {
    fn hold_profile(
        &self,
        profile: String,
        _reason: &str,
        _application_id: &str,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<u32> {
        let sender = header
            .sender()
            .ok_or_else(|| zbus::fdo::Error::Failed("a call without a sender".to_owned()))?;
        let mut holds = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
        holds.push((sender.to_owned(), profile));
        Ok(1)
    }
}

/// A fake power-profiles-daemon, which leaves the bus when dropped.
pub struct FakePowerProfiles {
    connection: Connection,
    holds: Arc<Mutex<Vec<Hold>>>,
}

impl FakePowerProfiles {
    /// Takes the daemon's name on `bus`.
    pub fn start(bus: &SystemBus) -> anyhow::Result<FakePowerProfiles> {
        let profiles = PowerProfiles::default();
        let holds = Arc::clone(&profiles.holds);
        let connection = Builder::address(bus.address())
            .serve_at(PATH, profiles)
            .name(BUS_NAME)
            .build();
        Ok(FakePowerProfiles {
            connection: block_on(connection)?,
            holds,
        })
    }

    /// Lets go of every profile, as the daemon does when one is chosen by hand.
    pub fn release(&self) -> anyhow::Result<()> {
        let holds = std::mem::take(&mut *self.holds.lock().unwrap_or_else(PoisonError::into_inner));
        for (program, _) in holds {
            block_on(self.connection.emit_signal(
                Some(program),
                PATH,
                BUS_NAME,
                "ProfileReleased",
                &1_u32,
            ))?;
        }
        Ok(())
    }

    /// The profiles held by programs that are still on the bus: a hold ends with its program.
    pub fn held(&self) -> anyhow::Result<Vec<String>> {
        let holds = self
            .holds
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        block_on(async {
            let bus = DBusProxy::new(&self.connection).await?;
            let mut held = Vec::new();
            for (program, profile) in holds {
                let is_there = bus
                    .name_has_owner(BusName::Unique(program))
                    .await
                    .context("the bus does not answer")?;
                if is_there {
                    held.push(profile);
                }
            }
            Ok(held)
        })
    }
}
