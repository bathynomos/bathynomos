//! Drives a cable and Wi-Fi networks with the client of the shell, checks that the shell repairs
//! a connection that carries nothing, then pairs headphones, against the image's own
//! NetworkManager, BlueZ and PipeWire.
//!
//! Runs in the player's session, so it also proves what polkit and the D-Bus policies let
//! that session do. The Wi-Fi radios are the kernel's simulated ones: `hostapd.conf` and
//! `hostapd-5ghz.conf` describe the networks in range. `bluetooth.py` emulates the Bluetooth
//! adapter and the headphones.
//!
//! With `time-server`, gives the time to those networks instead.
//!
//! Logs `check=<name>` after each check, then `done`; the first failure ends the run.

mod headphones;
mod network;
mod repair;
mod service;
mod time_server;

use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    tracing_subscriber::fmt().without_time().init();
    let result = if env::args().nth(1).as_deref() == Some("time-server") {
        time_server::serve()
    } else {
        async_io::block_on(async {
            network::check().await?;
            repair::check().await?;
            network::check_off().await?;
            headphones::check().await
        })
    };
    match result {
        Ok(()) => {
            println!("done");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("failed: {error:#}");
            ExitCode::FAILURE
        }
    }
}
