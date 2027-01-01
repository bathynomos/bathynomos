//! The sleep of the machine, once the tests ask for it.

use async_channel::Receiver;
use bathynomos_system::bus::system;
use bathynomos_system::logind;
use tracing::{error, info};

use crate::state::Input;

/// Tells whether the machine can sleep, then puts it to sleep each time it is
/// `asked`, and tells when it is awake again.
pub async fn serve(asked: Receiver<()>, report: impl Fn(Input)) {
    let can_sleep = async { logind::can_sleep(&system().await?).await };
    match can_sleep.await {
        Ok(can_sleep) => report(Input::CanSleep(can_sleep)),
        Err(error) => error!(%error, "cannot tell whether the machine can sleep"),
    }
    while asked.recv().await.is_ok() {
        info!("going to sleep");
        let slept = async { logind::sleep(&system().await?).await };
        report(match slept.await {
            Ok(slept) => {
                info!(slept, "awake");
                Input::Woke { slept }
            }
            Err(error) => {
                error!(%error, "the machine does not sleep");
                Input::SleepRefused
            }
        });
    }
}
