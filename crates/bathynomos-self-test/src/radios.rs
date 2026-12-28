//! The search with each radio, for as long as the tests need it.

use std::cell::Cell;
use std::fs;
use std::time::Duration;

use async_channel::Receiver;
use async_io::Timer;
use bathynomos_wireless::{bluetooth, network};
use futures_util::future;

use crate::state::{Radio, Reception};

/// Between two looks at the adapters of the kernel, which can be slow to come.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// Searches with each radio until it comes through `ended`, and reports what it
/// receives.
pub async fn search(ended: Receiver<Radio>, report: impl Fn(Radio, Reception)) {
    let (wifi, wifi_commands) = async_channel::unbounded();
    let (bluetooth, bluetooth_commands) = async_channel::unbounded();
    // Neither channel closes before the program ends.
    let _ = wifi.try_send(network::Command::Scan(true));
    let _ = bluetooth.try_send(bluetooth::Command::StartSearch);
    let received = Cell::new(Reception::default());
    let (turned_on, over) = (Cell::new(false), Cell::new(false));
    future::join4(
        network::serve(wifi_commands, |event| {
            if is_off(&event) && !over.get() && !turned_on.replace(true) {
                let _ = wifi.try_send(network::Command::SetWifi(true));
            }
            if let Some(reception) = by_wifi(&event) {
                report(Radio::Wifi, reception);
            }
        }),
        bluetooth::serve(bluetooth_commands, |event| {
            received.set(by_bluetooth(received.get(), &event));
            report(Radio::Bluetooth, received.get());
        }),
        async {
            while let Ok(radio) = ended.recv().await {
                match radio {
                    Radio::Wifi => {
                        over.set(true);
                        let _ = wifi.try_send(network::Command::Scan(false));
                        // As the player finds it in BathynomOS, where it is off at first.
                        if turned_on.get() {
                            let _ = wifi.try_send(network::Command::SetWifi(false));
                        }
                    }
                    Radio::Bluetooth => {
                        let _ = bluetooth.try_send(bluetooth::Command::StopSearch);
                    }
                }
            }
        },
        // No adapter, or no BlueZ: only the kernel tells which.
        async {
            loop {
                Timer::after(LOOK_AGAIN).await;
                if received.get() == Reception::Absent && has_adapter() {
                    report(Radio::Bluetooth, Reception::Refused);
                }
            }
        },
    )
    .await;
}

/// Whether the kernel has a Bluetooth adapter.
fn has_adapter() -> bool {
    fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut adapters| adapters.next().is_some())
}

/// Whether Wi-Fi is off, and can be turned on.
fn is_off(event: &network::Event) -> bool {
    match event {
        network::Event::State(Some(state)) => state
            .wifi
            .as_ref()
            .is_some_and(|wifi| !wifi.enabled && !wifi.hardware_blocked),
        _ => false,
    }
}

fn by_wifi(event: &network::Event) -> Option<Reception> {
    match event {
        network::Event::State(None) => Some(Reception::Nothing),
        network::Event::State(Some(state)) => Some(match &state.wifi {
            None => Reception::Absent,
            Some(wifi) if wifi.hardware_blocked => Reception::Nothing,
            Some(wifi) if !wifi.ready => Reception::Refused,
            // A known network out of range has no signal.
            Some(wifi) if wifi.networks.iter().any(|network| network.signal.is_some()) => {
                Reception::Heard
            }
            Some(_) => Reception::Nothing,
        }),
        _ => None,
    }
}

/// What Bluetooth receives after `event`, where it received `before`.
fn by_bluetooth(before: Reception, event: &bluetooth::Event) -> Reception {
    use bluetooth::{Adapter, Event, Failure};
    match event {
        Event::Adapter(Adapter::Absent) => Reception::Absent,
        // A search that failed is told of once, which an adapter turned on for it
        // does not change.
        Event::Adapter(_) if before == Reception::Absent => Reception::Nothing,
        // Its end comes with the end of the search.
        Event::SearchRecovered if before == Reception::Absent => before,
        // The switch of the machine keeps it off.
        Event::SearchFailed(Failure::Blocked) | Event::SearchRecovered => Reception::Nothing,
        Event::SearchFailed(_) => Reception::Refused,
        Event::Heard => Reception::Heard,
        _ => before,
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_wireless::bluetooth::{Adapter, Event, Failure};

    use super::*;

    #[test]
    fn a_failed_search_lasts_until_it_recovers_or_the_adapter_goes() {
        let on = Event::Adapter(Adapter::On);
        let failed = Event::SearchFailed(Failure::Other);
        for (events, received) in [
            (vec![&on], Reception::Nothing),
            (vec![&failed, &on], Reception::Refused),
            (
                vec![&failed, &on, &Event::SearchRecovered],
                Reception::Nothing,
            ),
            (
                vec![
                    &failed,
                    &Event::Adapter(Adapter::Absent),
                    &Event::SearchRecovered,
                ],
                Reception::Absent,
            ),
            (
                vec![&Event::Adapter(Adapter::Absent), &on],
                Reception::Nothing,
            ),
            (
                vec![&Event::SearchFailed(Failure::Blocked)],
                Reception::Nothing,
            ),
        ] {
            let after = events
                .iter()
                .copied()
                .fold(Reception::default(), by_bluetooth);
            assert_eq!(after, received, "{events:?}");
        }
    }

    #[test]
    fn wifi_is_absent_refused_or_silent() {
        let wifi = |ready, hardware_blocked| network::Wifi {
            enabled: true,
            hardware_blocked,
            ready,
            networks: Vec::new(),
            connection: None,
            failure: None,
        };
        for (wifi, received) in [
            (None, Reception::Absent),
            (Some(wifi(true, false)), Reception::Nothing),
            (Some(wifi(false, true)), Reception::Nothing),
            (Some(wifi(false, false)), Reception::Refused),
        ] {
            let state = network::State { wifi, wired: None };
            let event = network::Event::State(Some(state));
            assert_eq!(by_wifi(&event), Some(received));
        }
    }
}
