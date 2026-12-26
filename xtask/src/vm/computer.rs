//! The player's computer: the second machine of the `computer` scenario, built by
//! `cargo xtask test-computer` (`tests/computer`), and what its player does there.

use std::fs::{self, File};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use super::qemu::{self, Accel, escape};
use super::save::Save;
use super::{POLL_INTERVAL, ResultsDir, Vm};
use crate::arch::Arch;
use crate::spawn_error;

/// Where `cargo xtask test-computer` puts the disk and the kernel.
pub const BUILD_DIR: &str = "out/computer";
const DISK: &str = "computer.raw";
const KERNEL: &str = "computer.vmlinuz";
const KERNEL_CMDLINE: &str = "root=/dev/vda1 rw console=ttyS0 quiet \
                              systemd.firstboot=no systemd.show_status=false";

/// The network cards, by which the computer tells the cable to the console from the one to
/// the harness (`tests/computer/mkosi.extra/usr/lib/systemd/network`).
const HOME_CARD: &str = "52:54:00:00:00:01";
const HARNESS_CARD: &str = "52:54:00:00:00:02";

/// Port of Sunshine's page on the computer, and the account there.
const PAGE_PORT: u16 = 47990;
const ACCOUNT: &str = "player:password";
/// The name that the player gives the console there.
const CONSOLE_NAME: &str = "Living room";

/// Longest wait until Sunshine knows of the pairing whose digits the console shows.
const PAIRING_TIMEOUT: Duration = Duration::from_secs(10);

/// The lines that the test game writes (`tests/computer/game.c`).
const STARTED: &str = "started";
const CLOSED: &str = "closed";
const CONTROLLER_CONNECTED: &str = "controller connected";
const CONTROLLER_GONE: &str = "controller gone";
const PRESS: &str = "press";
const SECOND: &str = "second";

/// The computer, running until it is dropped.
pub struct Computer {
    vm: Vm,
    /// Port of the harness that leads to Sunshine's page.
    page_port: u16,
}

impl Computer {
    /// Starts the computer built in `built`, on the network of the console's cable.
    pub fn start(built: &Path, results: &ResultsDir, accel: Accel) -> Result<Self> {
        ensure!(
            Arch::HOST == Arch::X86_64,
            "the test computer has an x86-64 processor"
        );
        let page_port = free_port()?;
        let log = File::create(results.computer_log())?;
        let qemu = qemu::program(Arch::HOST);
        let child = Command::new(qemu)
            .args(args(built, results, accel, page_port))
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .map_err(|err| spawn_error(qemu, err))?;
        Ok(Self {
            vm: Vm(child),
            page_port,
        })
    }

    /// Fails unless `built` holds what [`Self::start`] needs.
    pub fn check_built(built: &Path) -> Result<()> {
        for file in [DISK, KERNEL] {
            let path = built.join(file);
            ensure!(
                path.is_file(),
                "{} not found; build it with `cargo xtask test-computer`",
                path.display()
            );
        }
        Ok(())
    }

    /// Types the digits that the console shows, in Sunshine's page.
    pub fn type_digits(&self, digits: &str) -> Result<()> {
        let deadline = Instant::now() + PAIRING_TIMEOUT;
        let id = loop {
            let waiting = self.page("GET", "/api/pin", None)?;
            if let Some(id) = waiting["pairings"][0]["id"].as_str() {
                break id.to_owned();
            }
            ensure!(
                Instant::now() < deadline,
                "Sunshine waits for no digits: {waiting}"
            );
            sleep(POLL_INTERVAL);
        };
        let digits = json!({ "pairing_id": id, "pin": digits, "name": CONSOLE_NAME });
        self.page("POST", "/api/pin", Some(&digits)).map(drop)
    }

    /// Cuts its power.
    pub fn turn_off(&mut self) {
        self.vm.kill();
    }

    /// Asks Sunshine's page, as the browser of the player does.
    fn page(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let mut curl = Command::new("curl");
        // Sunshine signs its own certificate.
        curl.args(["--insecure", "--silent", "--show-error", "--fail"])
            .args(["--noproxy", "*", "--max-time", "10"])
            .args(["--user", ACCOUNT, "--request", method]);
        if let Some(body) = body {
            let token = self.page("GET", "/api/csrf-token", None)?;
            let token = token["csrf_token"].as_str().context("no CSRF token")?;
            curl.args(["--header", "Content-Type: application/json"])
                .args(["--header", &format!("X-CSRF-Token: {token}")])
                .args(["--data", &body.to_string()]);
        }
        let output = curl
            .arg(format!("https://127.0.0.1:{}{path}", self.page_port))
            .output()
            .map_err(|err| spawn_error("curl", err))?;
        ensure!(
            output.status.success(),
            "Sunshine's page {path}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        serde_json::from_slice(&output.stdout)
            .with_context(|| format!("Sunshine's page {path} gave no JSON"))
    }
}

/// A port of the harness that nothing uses.
fn free_port() -> Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).context("no free port")?;
    Ok(listener.local_addr()?.port())
}

fn args(built: &Path, results: &ResultsDir, accel: Accel, page_port: u16) -> Vec<String> {
    let path = |path: PathBuf| escape(&path.display().to_string());
    let cpu = match accel {
        Accel::Kvm => "host",
        Accel::Tcg => "max",
    };
    [
        ("-machine", "q35".to_owned()),
        ("-accel", accel.name().to_owned()),
        ("-cpu", cpu.to_owned()),
        ("-m", "2048".to_owned()),
        ("-smp", "2".to_owned()),
        // The kernel is an option of its own, which takes a comma as it is.
        ("-kernel", built.join(KERNEL).display().to_string()),
        ("-append", KERNEL_CMDLINE.to_owned()),
        (
            "-drive",
            format!(
                "if=virtio,format=raw,snapshot=on,file={}",
                path(built.join(DISK))
            ),
        ),
        // A screen that the processor draws.
        ("-vga", "none".to_owned()),
        ("-device", "virtio-vga,xres=1280,yres=720".to_owned()),
        ("-display", "none".to_owned()),
        ("-nic", "none".to_owned()),
        (
            "-netdev",
            qemu::home_network(&results.computer_cable(), &results.console_cable()),
        ),
        ("-device", network_card(qemu::HOME_NETWORK, HOME_CARD)),
        (
            "-netdev",
            format!("user,id=harness,restrict=on,hostfwd=tcp:127.0.0.1:{page_port}-:{PAGE_PORT}"),
        ),
        ("-device", network_card("harness", HARNESS_CARD)),
        ("-device", "virtio-serial-pci".to_owned()),
        (
            "-chardev",
            format!("file,id=game,path={}", path(results.computer_game())),
        ),
        (
            "-device",
            "virtserialport,chardev=game,name=game".to_owned(),
        ),
        (
            "-chardev",
            format!(
                "file,id=serial0,path={}",
                path(results.computer_serial_log())
            ),
        ),
        ("-serial", "chardev:serial0".to_owned()),
    ]
    .into_iter()
    .flat_map(|(option, value)| [option.to_owned(), value])
    .collect()
}

fn network_card(network: &str, address: &str) -> String {
    format!("virtio-net-pci,netdev={network},mac={address},romfile=")
}

/// Checks what the test game wrote of a play of `played` seconds, left for home once and then
/// closed, and returns the seconds it played.
pub fn check_game(record: &Path, played: u32) -> Result<u32> {
    let record = fs::read_to_string(record)
        .with_context(|| format!("failed to read {}", record.display()))?;
    let count = |line| record.lines().filter(|other| *other == line).count();
    let save = Save {
        boots: u32::try_from(count(STARTED))?,
        seconds: u32::try_from(count(SECOND))?,
        presses: u32::try_from(count(PRESS))?,
    };
    save.check(1, played)?;

    let events: Vec<&str> = record
        .lines()
        .filter(|line| ![SECOND, PRESS].contains(line))
        .collect();
    // The controller goes with the console, and may still be there as the game closes.
    let [
        STARTED,
        CONTROLLER_CONNECTED,
        CONTROLLER_GONE,
        CONTROLLER_CONNECTED,
        end @ ..,
    ] = events.as_slice()
    else {
        bail!("the game did not go on after a trip to home: {events:?}");
    };
    ensure!(
        matches!(end, [CLOSED] | [CONTROLLER_GONE, CLOSED]),
        "the game was not closed on the computer: {events:?}"
    );
    Ok(save.seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_machines_are_alone_on_their_network() {
        let results = ResultsDir::new("/r".into());
        let args = args(Path::new("/out/a,b"), &results, Accel::Kvm, 40123);
        let values = |option: &str| -> Vec<&str> {
            args.windows(2)
                .filter(|pair| pair[0] == option)
                .map(|pair| pair[1].as_str())
                .collect()
        };
        assert_eq!(
            values("-netdev"),
            [
                "dgram,id=home,local.type=unix,local.path=/r/computer-cable.sock,\
                 remote.type=unix,remote.path=/r/console-cable.sock",
                "user,id=harness,restrict=on,hostfwd=tcp:127.0.0.1:40123-:47990",
            ]
        );
        assert_eq!(values("-kernel"), ["/out/a,b/computer.vmlinuz"]);
        assert_eq!(
            values("-drive"),
            ["if=virtio,format=raw,snapshot=on,file=/out/a,,b/computer.raw"]
        );
    }

    #[test]
    fn the_game_goes_on_while_the_player_is_home_and_is_closed_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("game.log");
        let check = |events: &[&str]| -> Result<u32> {
            // Twenty-seven seconds of the recording, with its presses.
            let mut lines = events.to_vec();
            let at = lines.len().min(2);
            lines.splice(at..at, [vec![SECOND; 27], vec![PRESS; 42]].concat());
            fs::write(&path, lines.join("\n") + "\n")?;
            check_game(&path, 27)
        };
        let (on, off) = (CONTROLLER_CONNECTED, CONTROLLER_GONE);
        assert_eq!(check(&[STARTED, on, off, on, off, CLOSED])?, 27);
        assert_eq!(check(&[STARTED, on, off, on, CLOSED])?, 27);
        // Started again instead of gone back to, left open, or never left for home.
        assert!(check(&[STARTED, on, off, STARTED, on, CLOSED]).is_err());
        assert!(check(&[STARTED, on, off, on, off]).is_err());
        assert!(check(&[STARTED, on, off, CLOSED]).is_err());
        Ok(())
    }
}
