//! Sleep, restart and power off through logind (`docs/design/lifecycle.md`,
//! "Sleep and wake" and "Power off and restart"), the lid
//! (`docs/design/multi-screen.md`, "Lid") and the backlight.
//!
//! The shell holds a delay inhibitor for sleep and shutdown while the console
//! is awake. `PrepareForSleep(true)` gives it the time to pause a game, and
//! `PrepareForShutdown(true)` to close it; it then releases the inhibitor and
//! the system goes on. It takes a new one on `PrepareForSleep(false)`, or if
//! the shutdown is cancelled. A write to the storage holds a second one, which
//! blocks sleep.
//!
//! While the console sleeps, an alarm wakes it from time to time to look at its
//! battery (`docs/design/lifecycle.md`, "Battery during sleep").

use std::fs;
use std::path::Path;
use std::time::Duration;

use async_io::Timer;
use futures_util::{StreamExt, future, stream};
use tracing::{debug, error, info, warn};
use zbus::fdo::PropertiesProxy;
use zbus::proxy::CacheProperties;
use zbus::{Connection, OwnedFd};

use crate::battery_alarm::{BatteryAlarm, check_after};
use crate::state::{DisplayEvent, Input, PowerRequest};
use crate::upower;
use bathynomos_system::bus::{CALL_TIMEOUT, RECONNECT_AFTER, system, system_waiting, within};
use bathynomos_system::system_units;

const DESTINATION: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
/// The session of the caller, or the one its user has on the seat.
const SESSION_PATH: &str = "/org/freedesktop/login1/session/auto";
const SESSION: &str = "org.freedesktop.login1.Session";
/// logind's error for a sleep or power off asked while another is under
/// way.
const OPERATION_IN_PROGRESS: &str = "org.freedesktop.login1.OperationInProgress";
/// The longest wait for the answer to a request, connection included: past it,
/// the request is not sent any more.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest wait for the battery, during which a sleep or a wake waits: shorter
/// than logind waits for the shell.
const BATTERY_TIMEOUT: Duration = Duration::from_secs(2);
/// How long UPower has to read the battery anew once the console wakes. It does so by
/// itself, and tells nothing when the battery has not changed.
const BATTERY_READ_WITHIN: Duration = Duration::from_secs(1);
/// How long the console sleeps before it looks again at a battery that it could not
/// read.
const CHECK_UNREAD_AFTER: Duration = Duration::from_mins(30);
/// What the kernel has counted of its suspensions since it started.
const SUSPENSIONS: &str = "/sys/power/suspend_stats";

/// logind's manager, its properties read anew each time: it tells of no
/// change to some.
async fn manager(bus: &Connection) -> zbus::Result<zbus::Proxy<'static>> {
    zbus::proxy::Builder::new(bus)
        .destination(DESTINATION)
        .path(PATH)
        .interface(MANAGER)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// What an inhibitor holds back, until its descriptor is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inhibit {
    /// Sleep and shutdown wait, up to logind's `InhibitDelayMaxSec`.
    Delay,
    /// The console does not go to sleep during a write, not even when its lid
    /// closes. logind looks at a closed lid again once the write ends.
    Sleep,
}

/// Takes an inhibitor.
pub async fn inhibit(inhibit: Inhibit) -> zbus::Result<OwnedFd> {
    within(CALL_TIMEOUT, async {
        inhibit_through(&system().await?, inhibit).await
    })
    .await
}

pub(crate) async fn inhibit_through(bus: &Connection, inhibit: Inhibit) -> zbus::Result<OwnedFd> {
    let (what, why, mode) = match inhibit {
        Inhibit::Delay => (
            "sleep:shutdown",
            "Save the game before the console stops",
            "delay",
        ),
        Inhibit::Sleep => ("sleep", "Finish writing to the storage", "block"),
    };
    let reply = bus
        .call_method(
            Some(DESTINATION),
            PATH,
            Some(MANAGER),
            "Inhibit",
            &(what, "BathynomOS", why, mode),
        )
        .await?;
    reply.body().deserialize()
}

/// Keeps the console awake during a write, or else lets a sleep delay the write.
pub(crate) async fn stay_awake(bus: &Connection) -> Option<OwnedFd> {
    inhibit_through(bus, Inhibit::Sleep)
        .await
        .inspect_err(|error| warn!(%error, "cannot keep the console awake"))
        .ok()
}

/// logind's answer to a [`PowerRequest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// It is about to happen: logind announces it.
    Accepted,
    /// The console cannot sleep, `CanSuspend` says.
    Unavailable,
    /// A sleep or a power off is already under way, such as logind's own
    /// on a long press of the power key.
    UnderWay,
}

/// What the state machine asks of the system about sleep and power.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerCommand {
    /// A sleep, a restart or a power off.
    Request(PowerRequest),
    /// Reports whether the console can sleep.
    ReadSleepAvailable,
    /// Restarts the console, whose next start erases everything the player
    /// has.
    RequestReset,
}

/// Serves `commands` until their channel closes, each on its own: neither a
/// game that starts slowly nor a slow answer to another command holds one
/// back. The inhibitor, released after the game commands, keeps the order
/// that saves need.
pub async fn serve(commands: async_channel::Receiver<PowerCommand>, report: impl Fn(Input)) {
    serve_through(system_waiting, commands, report).await;
}

async fn serve_through(
    connect: impl AsyncFn(Option<Duration>) -> zbus::Result<Connection>,
    commands: async_channel::Receiver<PowerCommand>,
    report: impl Fn(Input),
) {
    let (connect, report) = (&connect, &report);
    commands
        .for_each_concurrent(None, |command| async move {
            match command {
                PowerCommand::Request(asked) => {
                    let answer = within(REQUEST_TIMEOUT, async {
                        request(&connect(Some(CALL_TIMEOUT)).await?, asked).await
                    });
                    report_answer(asked, answer.await, report);
                }
                PowerCommand::ReadSleepAvailable => {
                    let answer = async { can_sleep(&connect(Some(CALL_TIMEOUT)).await?).await };
                    match answer.await {
                        Ok(available) => report(Input::SleepAvailable(available)),
                        Err(error) => debug!(%error, "cannot tell whether the console can sleep"),
                    }
                }
                PowerCommand::RequestReset => {
                    // Without a limit: a late answer would come after the
                    // player was told that nothing is erased.
                    let reset = async {
                        system_units::run(&connect(None).await?, system_units::FACTORY_RESET).await
                    };
                    report(match reset.await {
                        // The bus goes away as the console restarts.
                        Ok(()) | Err(system_units::Error::Lost) => Input::ShuttingDown,
                        Err(error) => {
                            error!(%error, "cannot reset the console");
                            Input::ResetRefused
                        }
                    });
                }
            }
        })
        .await;
}

/// What logind accepts, it announces; the rest is reported here.
fn report_answer(asked: PowerRequest, answer: zbus::Result<Answer>, report: &impl Fn(Input)) {
    match answer {
        Ok(Answer::Accepted) => {}
        Ok(Answer::Unavailable) => {
            info!("the console cannot sleep");
            report(Input::SleepAvailable(false));
            report(Input::RequestRefused(asked));
        }
        Ok(Answer::UnderWay) => {
            info!(?asked, "a sleep or power off is already under way");
            report(Input::RequestDropped(asked));
        }
        Err(error) => {
            error!(?asked, %error, "logind refused");
            report(Input::RequestRefused(asked));
        }
    }
}

/// Whether the console can sleep, now or once a write that blocks sleep ends
/// (`docs/design/lifecycle.md`, "Availability").
async fn can_sleep(bus: &Connection) -> zbus::Result<bool> {
    let reply = bus
        .call_method(Some(DESTINATION), PATH, Some(MANAGER), "CanSuspend", &())
        .await?;
    let answer: String = reply.body().deserialize()?;
    debug!(answer, "CanSuspend");
    Ok(matches!(answer.as_str(), "yes" | "inhibited"))
}

/// Asks logind for `request`, as the user of the active session.
async fn request(bus: &Connection, request: PowerRequest) -> zbus::Result<Answer> {
    let method = match request {
        PowerRequest::Sleep if !can_sleep(bus).await? => return Ok(Answer::Unavailable),
        PowerRequest::Sleep => "Suspend",
        PowerRequest::Restart => "Reboot",
        PowerRequest::PowerOff => "PowerOff",
    };
    match bus
        .call_method(Some(DESTINATION), PATH, Some(MANAGER), method, &(false,))
        .await
    {
        Ok(_) => Ok(Answer::Accepted),
        Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == OPERATION_IN_PROGRESS => {
            Ok(Answer::UnderWay)
        }
        Err(error) => Err(error),
    }
}

/// Sets the raw brightness of the backlight `name`, as the user of the
/// session on the seat.
pub async fn set_backlight(name: &str, raw: u32) -> zbus::Result<()> {
    system()
        .await?
        .call_method(
            Some(DESTINATION),
            SESSION_PATH,
            Some(SESSION),
            "SetBrightness",
            &("backlight", name, raw),
        )
        .await?;
    Ok(())
}

/// Reports whether the console can sleep, and the sleeps and shutdowns that
/// logind announces, for as long as the process lives.
pub async fn watch_power(report: impl Fn(Input)) {
    let mut announced = Announced::default();
    let alarm = BatteryAlarm::new()
        .inspect_err(|error| warn!(%error, "the battery is not looked at during sleep"))
        .ok();
    let mut lost = false;
    loop {
        let result = match system().await {
            Ok(bus) => {
                watch(&bus, &mut announced, alarm.as_ref(), &report, || {
                    lost = false
                })
                .await
            }
            Err(error) => Err(error),
        };
        if !std::mem::replace(&mut lost, true) {
            let error = result.err().map(|error| error.to_string());
            error!(
                error,
                "cannot follow sleep and shutdown: games are not saved before them"
            );
        }
        Timer::after(RECONNECT_AFTER).await;
    }
}

/// What logind announces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Sleep,
    Shutdown,
}

/// What logind has announced and not ended yet. It is told by signals, in
/// their order, and by properties where a signal may have been missed.
#[derive(Debug, Default)]
struct Announced {
    sleep: bool,
    shutdown: bool,
    /// The suspensions before the sleep.
    suspensions: Option<Suspensions>,
}

impl Announced {
    /// Takes in that `phase` is under way or not, after these `suspensions` if they are
    /// known; returns what changes.
    fn update(
        &mut self,
        phase: Phase,
        under_way: bool,
        suspensions: Option<Suspensions>,
    ) -> Option<Input> {
        let known = match phase {
            Phase::Sleep => &mut self.sleep,
            Phase::Shutdown => &mut self.shutdown,
        };
        if std::mem::replace(known, under_way) == under_way {
            return None;
        }
        info!(?phase, under_way, "logind prepares");
        Some(match (phase, under_way) {
            (Phase::Sleep, true) => {
                self.suspensions = suspensions;
                Input::GoingToSleep
            }
            (Phase::Sleep, false) => {
                let before = self.suspensions.take();
                let refused = before
                    .zip(suspensions)
                    .is_some_and(|(before, after)| after.only_failed_since(before));
                if refused {
                    warn!("the kernel did not suspend");
                    Input::StayedAwake
                } else {
                    Input::Woke
                }
            }
            (Phase::Shutdown, true) => Input::ShuttingDown,
            (Phase::Shutdown, false) => Input::ShutdownCancelled,
        })
    }
}

/// How many times the kernel suspended the system, and how many times it could not. logind
/// tells the end of a sleep the same way in both cases.
#[derive(Debug, Clone, Copy)]
struct Suspensions {
    done: u32,
    failed: u32,
}

impl Suspensions {
    fn read() -> Option<Self> {
        let count = |name| {
            let text = fs::read_to_string(Path::new(SUSPENSIONS).join(name)).ok()?;
            text.trim().parse().ok()
        };
        Some(Self {
            done: count("success")?,
            failed: count("fail")?,
        })
    }

    /// Whether the kernel tried since `before` and never suspended. The counts are equal
    /// when the shell heard of the sleep only once it had passed.
    fn only_failed_since(self, before: Self) -> bool {
        self.done == before.done && self.failed > before.failed
    }
}

/// Follows logind until the bus connection ends; `following` runs once it
/// does.
async fn watch(
    bus: &Connection,
    announced: &mut Announced,
    alarm: Option<&BatteryAlarm>,
    report: &impl Fn(Input),
    following: impl FnOnce(),
) -> zbus::Result<()> {
    let manager = manager(bus).await?;
    let signals = manager.receive_all_signals().await?;
    let started = manager.receive_owner_changed().await?;
    let mut events = stream::select(
        signals.map(Some),
        started.filter_map(|owner| future::ready(owner.map(|_| None))),
    );
    following();
    catch_up(&manager, announced, report).await;
    while let Some(event) = events.next().await {
        let Some(signal) = event else {
            catch_up(&manager, announced, report).await;
            continue;
        };
        let phase = match signal.header().member().map(|member| member.as_str()) {
            Some("PrepareForSleep") => Phase::Sleep,
            Some("PrepareForShutdown") => Phase::Shutdown,
            _ => continue,
        };
        match signal.body().deserialize() {
            Ok(under_way) => {
                if let Some(input) = announced.update(phase, under_way, Suspensions::read()) {
                    let input = match alarm {
                        Some(alarm) => follow_alarm(bus, alarm, input, report).await,
                        None => input,
                    };
                    report(input);
                }
            }
            Err(error) => error!(?phase, %error, "a signal of logind cannot be read"),
        }
    }
    Ok(())
}

/// Sets the alarm before a sleep and stops it after. If it is what woke the console,
/// reports the battery, sets the alarm anew, since the sleep may go on, and returns
/// [`Input::WokeForBattery`]; otherwise returns `input`.
async fn follow_alarm(
    bus: &Connection,
    alarm: &BatteryAlarm,
    input: Input,
    report: &impl Fn(Input),
) -> Input {
    let rang = matches!(input, Input::Woke) && alarm.rang();
    if rang {
        Timer::after(BATTERY_READ_WITHIN).await;
    }
    let mut after = None;
    if rang || matches!(input, Input::GoingToSleep) {
        after = match within(BATTERY_TIMEOUT, upower::read(bus)).await {
            Ok(battery) => {
                if rang {
                    report(Input::Battery(battery));
                }
                battery.map(|battery| check_after(battery.percent))
            }
            Err(error) => {
                warn!(%error, "cannot read the battery");
                Some(CHECK_UNREAD_AFTER)
            }
        };
    }
    match alarm.set(after) {
        Ok(()) => {
            if let Some(after) = after {
                info!(seconds = after.as_secs(), "alarm set for the battery");
            }
        }
        Err(error) => warn!(%error, "cannot set the alarm for the battery"),
    }
    if rang {
        info!("woken to look at the battery");
        Input::WokeForBattery
    } else {
        input
    }
}

/// Reads what logind may have told before it was followed, or before it
/// started again.
async fn catch_up(manager: &zbus::Proxy<'_>, announced: &mut Announced, report: &impl Fn(Input)) {
    for (phase, property) in [
        (Phase::Sleep, "PreparingForSleep"),
        (Phase::Shutdown, "PreparingForShutdown"),
    ] {
        match manager.get_property(property).await {
            Ok(under_way) => {
                if let Some(input) = announced.update(phase, under_way, Suspensions::read()) {
                    report(input);
                }
            }
            Err(error) => warn!(property, %error, "logind does not tell"),
        }
    }
    match can_sleep(manager.connection()).await {
        Ok(available) => {
            info!(available, "sleep");
            report(Input::SleepAvailable(available));
        }
        Err(error) => warn!(%error, "cannot tell whether the console can sleep"),
    }
}

/// Reports logind's `LidClosed`, now and at each change, for as long as the
/// process lives. The lid counts as open while it cannot be followed; while it
/// is, the last answer stays.
pub async fn watch_lid(report: impl Fn(Input)) {
    let lid = |closed| report(Input::Display(DisplayEvent::LidClosed(closed)));
    let mut lost = false;
    loop {
        let result = follow_lid(&lid, || lost = false).await;
        if !std::mem::replace(&mut lost, true) {
            let error = result.err().map(|error| error.to_string());
            error!(error, "cannot follow the lid: it counts as open");
            lid(false);
        }
        Timer::after(RECONNECT_AFTER).await;
    }
}

/// Follows the lid until the bus connection ends; `following` runs once it
/// does.
async fn follow_lid(report: &impl Fn(bool), following: impl FnOnce()) -> zbus::Result<()> {
    let bus = system().await?;
    let manager = manager(&bus).await?;
    let properties = PropertiesProxy::new(&bus, DESTINATION, PATH).await?;
    let changed = properties.receive_properties_changed().await?;
    // logind tells of no change when it starts again.
    let started = manager.receive_owner_changed().await?;
    let mut events = stream::select(
        changed.map(|_| ()),
        started.filter_map(|owner| future::ready(owner.map(|_| ()))),
    );
    let closed = manager.get_property("LidClosed").await?;
    following();
    report(closed);
    while events.next().await.is_some() {
        match manager.get_property("LidClosed").await {
            Ok(closed) => report(closed),
            Err(error) => warn!(%error, "cannot read the lid: it counts as before"),
        }
    }
    Ok(())
}

/// A logind for the tests of what keeps the console awake.
#[cfg(test)]
pub(crate) mod stand_in {
    use std::io::{self, Read};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
    use std::thread;

    use zbus::connection::Builder;

    use super::*;

    struct Logind(Sender<Inhibitor>);

    /// What keeps the console awake during a write.
    pub(crate) struct Inhibitor(Receiver<()>);

    impl Inhibitor {
        pub(crate) fn is_held(&self) -> bool {
            self.0.try_recv() == Err(TryRecvError::Empty)
        }

        pub(crate) fn wait_release(&self, timeout: Duration) -> Result<(), RecvTimeoutError> {
            self.0.recv_timeout(timeout)
        }
    }

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl Logind {
        fn inhibit(
            &self,
            what: &str,
            _who: &str,
            _why: &str,
            mode: &str,
        ) -> zbus::fdo::Result<OwnedFd> {
            if (what, mode) != ("sleep", "block") {
                return Err(zbus::fdo::Error::InvalidArgs(format!("{mode} {what}")));
            }
            let failed = |error: io::Error| zbus::fdo::Error::IOError(error.to_string());
            let (mut reader, writer) = io::pipe().map_err(failed)?;
            let (sender, released) = mpsc::channel();
            thread::spawn(move || {
                // Every copy of the other end closes with the inhibitor.
                let _ = reader.read(&mut [0]);
                // The test may have ended.
                let _ = sender.send(());
            });
            // The test may have ended.
            let _ = self.0.send(Inhibitor(released));
            Ok(std::os::fd::OwnedFd::from(writer).into())
        }
    }

    /// Starts it on the bus at `address`, until the connection is dropped; tells
    /// of each inhibitor that it gives.
    pub(crate) async fn start(address: &str) -> zbus::Result<(Connection, Receiver<Inhibitor>)> {
        let (sender, inhibitors) = mpsc::channel();
        let bus = Builder::address(address)
            .name(DESTINATION)
            .serve_at(PATH, Logind(sender))
            .build()
            .await?;
        Ok((bus, inhibitors))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs::File;
    use std::io::{self, Seek, Write};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;

    use async_io::block_on;
    use bathynomos_test_inputplumber::{DisplayDevice, FakeUPower, SystemBus};
    use rustix::time::TimerfdClockId;
    use zbus::connection::Builder;
    use zbus::object_server::SignalEmitter;

    use super::*;
    use crate::state::{Battery, Charge, Warning};

    const TIMEOUT: Duration = Duration::from_secs(10);

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.freedesktop.login1")]
    enum Refusal {
        #[zbus(error)]
        Bus(zbus::Error),
        OperationInProgress(String),
        SleepVerbNotSupported(String),
    }

    /// logind's manager: it sleeps, refuses to restart, and is already
    /// powering off.
    struct FakeLogind {
        /// Whether the console can sleep.
        can_suspend: &'static str,
        /// How long it takes to tell that.
        delay: Duration,
    }

    impl Default for FakeLogind {
        fn default() -> Self {
            Self {
                can_suspend: "yes",
                delay: Duration::ZERO,
            }
        }
    }

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl FakeLogind {
        async fn can_suspend(&self) -> &str {
            Timer::after(self.delay).await;
            self.can_suspend
        }

        fn suspend(&self, _interactive: bool) {}

        /// The descriptor names what was asked.
        fn inhibit(
            &self,
            what: &str,
            _who: &str,
            _why: &str,
            mode: &str,
        ) -> zbus::fdo::Result<OwnedFd> {
            let written = || -> io::Result<File> {
                let mut asked = tempfile::tempfile()?;
                write!(asked, "{mode} {what}")?;
                asked.rewind()?;
                Ok(asked)
            };
            let asked = written().map_err(|error| zbus::fdo::Error::IOError(error.to_string()))?;
            Ok(std::os::fd::OwnedFd::from(asked).into())
        }

        fn reboot(&self, _interactive: bool) -> Result<(), Refusal> {
            Err(Refusal::SleepVerbNotSupported("no".into()))
        }

        fn power_off(&self, _interactive: bool) -> Result<(), Refusal> {
            Err(Refusal::OperationInProgress("already".into()))
        }

        #[zbus(property)]
        fn preparing_for_sleep(&self) -> bool {
            false
        }

        #[zbus(property)]
        fn preparing_for_shutdown(&self) -> bool {
            false
        }

        #[zbus(signal)]
        async fn prepare_for_sleep(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;

        #[zbus(signal)]
        async fn prepare_for_shutdown(emitter: &SignalEmitter<'_>, start: bool)
        -> zbus::Result<()>;
    }

    async fn start_logind(bus: &SystemBus, fake: FakeLogind) -> zbus::Result<Connection> {
        Builder::address(bus.address())
            .name(DESTINATION)
            .serve_at(PATH, fake)
            .build()
            .await
    }

    /// Follows logind on `bus` on a thread of its own; returns the reports.
    fn follow(bus: Connection) -> Receiver<Input> {
        let (sender, reports) = mpsc::channel();
        thread::spawn(move || {
            block_on(async {
                // The test may have ended.
                let report = |input| {
                    let _ = sender.send(input);
                };
                watch(&bus, &mut Announced::default(), None, &report, || ()).await
            })
        });
        reports
    }

    #[test]
    fn a_sleep_is_refused_only_when_the_kernel_counts_failures_alone() {
        let count = |done, failed| Some(Suspensions { done, failed });
        let sleep = |after| {
            let mut announced = Announced::default();
            announced.update(Phase::Sleep, true, count(3, 1));
            announced.update(Phase::Sleep, false, after)
        };
        assert!(matches!(sleep(count(3, 2)), Some(Input::StayedAwake)));
        for after in [count(4, 1), count(4, 2), count(3, 1), None] {
            assert!(matches!(sleep(after), Some(Input::Woke)));
        }
    }

    #[test]
    fn sleep_and_shutdown_are_reported_in_order_and_after_a_restart_of_logind() -> TestResult {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        let logind = block_on(start_logind(&bus, FakeLogind::default()))?;
        let reports = follow(block_on(Builder::address(bus.address()).build())?);
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::SleepAvailable(true)
        ));
        block_on(async {
            let emitter = SignalEmitter::new(&logind, PATH)?;
            FakeLogind::prepare_for_sleep(&emitter, true).await?;
            FakeLogind::prepare_for_sleep(&emitter, false).await?;
            FakeLogind::prepare_for_shutdown(&emitter, true).await?;
            FakeLogind::prepare_for_shutdown(&emitter, false).await?;
            FakeLogind::prepare_for_sleep(&emitter, true).await
        })?;
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::GoingToSleep
        ));
        assert!(matches!(reports.recv_timeout(TIMEOUT)?, Input::Woke));
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::ShuttingDown
        ));
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::ShutdownCancelled
        ));
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::GoingToSleep
        ));

        block_on(logind.close())?;
        let _logind = block_on(start_logind(&bus, FakeLogind::default()))?;
        assert!(
            matches!(reports.recv_timeout(TIMEOUT)?, Input::Woke),
            "the new logind does not prepare a sleep"
        );
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::SleepAvailable(true)
        ));
        Ok(())
    }

    #[test]
    fn the_alarm_wakes_a_sleeping_console_to_look_at_its_battery() -> TestResult {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        let battery = DisplayDevice {
            present: true,
            percentage: 40.0,
            state: 2,
            warning_level: 1,
        };
        let upower = FakeUPower::start(&bus, battery)?;
        let console = block_on(Builder::address(bus.address()).build())?;
        let alarm = BatteryAlarm::on(TimerfdClockId::Boottime)?;
        let reports = RefCell::new(Vec::new());
        let follow = |input| {
            let report = |input| reports.borrow_mut().push(input);
            let input = block_on(follow_alarm(&console, &alarm, input, &report));
            (input, reports.take())
        };
        let ring = || -> TestResult {
            alarm.set(Some(Duration::from_millis(1)))?;
            thread::sleep(Duration::from_millis(20));
            Ok(())
        };
        assert_eq!(follow(Input::GoingToSleep), (Input::GoingToSleep, vec![]));
        assert_eq!(alarm.remaining_minutes()?, 119);
        ring()?;
        let read = Input::Battery(Some(Battery {
            percent: 40,
            charge: Charge::Discharging,
            warning: Warning::None,
        }));
        assert_eq!(follow(Input::Woke), (Input::WokeForBattery, vec![read]));
        assert_eq!(alarm.remaining_minutes()?, 119, "for the rest of the sleep");

        assert_eq!(follow(Input::Woke), (Input::Woke, vec![]), "by the player");
        assert_eq!(alarm.remaining_minutes()?, 0);

        ring()?;
        assert_eq!(
            follow(Input::StayedAwake),
            (Input::StayedAwake, vec![]),
            "nothing to look at"
        );

        drop(upower);
        follow(Input::GoingToSleep);
        assert_eq!(alarm.remaining_minutes()?, 29, "without UPower");
        Ok(())
    }

    #[test]
    fn a_request_does_not_wait_behind_slow_answers() -> TestResult {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        let slow = FakeLogind {
            delay: Duration::from_secs(60),
            ..FakeLogind::default()
        };
        let _logind = block_on(start_logind(&bus, slow))?;
        let (commands, receiver) = async_channel::unbounded();
        for _ in 0..4 {
            commands.try_send(PowerCommand::ReadSleepAvailable)?;
        }
        commands.try_send(PowerCommand::Request(PowerRequest::Restart))?;
        let (sender, reports) = mpsc::channel();
        let address = bus.address().to_owned();
        thread::spawn(move || {
            block_on(serve_through(
                async |_| Builder::address(address.as_str()).build().await,
                receiver,
                |input| {
                    // The test may have ended.
                    let _ = sender.send(input);
                },
            ));
        });
        assert!(matches!(
            reports.recv_timeout(TIMEOUT)?,
            Input::RequestRefused(PowerRequest::Restart)
        ));
        Ok(())
    }

    #[test]
    fn a_write_blocks_sleep_and_a_game_delays_sleep_and_shutdown() -> TestResult {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        let _logind = block_on(start_logind(&bus, FakeLogind::default()))?;
        let console = block_on(Builder::address(bus.address()).build())?;
        let asked = |inhibit| -> Result<String, Box<dyn std::error::Error>> {
            let held = block_on(inhibit_through(&console, inhibit))?;
            let held = std::os::fd::OwnedFd::from(held);
            Ok(io::read_to_string(File::from(held))?)
        };
        assert_eq!(asked(Inhibit::Sleep)?, "block sleep");
        assert_eq!(asked(Inhibit::Delay)?, "delay sleep:shutdown");
        Ok(())
    }

    #[test]
    fn a_write_that_blocks_sleep_does_not_make_it_unavailable() -> TestResult {
        for (can_suspend, available) in [
            ("yes", true),
            ("inhibited", true),
            ("no", false),
            ("na", false),
        ] {
            let dir = tempfile::tempdir()?;
            let bus = SystemBus::start(dir.path())?;
            let logind = FakeLogind {
                can_suspend,
                ..FakeLogind::default()
            };
            let _logind = block_on(start_logind(&bus, logind))?;
            let console = block_on(Builder::address(bus.address()).build())?;
            assert_eq!(block_on(can_sleep(&console))?, available, "{can_suspend}");
        }
        Ok(())
    }

    #[test]
    fn a_request_is_accepted_refused_or_already_under_way() -> TestResult {
        let dir = tempfile::tempdir()?;
        let bus = SystemBus::start(dir.path())?;
        let _logind = block_on(start_logind(&bus, FakeLogind::default()))?;
        let console = block_on(Builder::address(bus.address()).build())?;
        let ask = |asked| block_on(request(&console, asked));
        assert_eq!(ask(PowerRequest::Sleep)?, Answer::Accepted);
        assert_eq!(ask(PowerRequest::PowerOff)?, Answer::UnderWay);
        assert!(ask(PowerRequest::Restart).is_err());
        Ok(())
    }
}
