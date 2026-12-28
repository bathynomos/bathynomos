//! The alarm that wakes a sleeping console to look at its battery
//! (`docs/design/lifecycle.md`, "Battery during sleep").
//!
//! It is the kernel's `CLOCK_BOOTTIME_ALARM`, which rings on the real-time clock of
//! the machine. It takes `CAP_WAKE_ALARM`, which pam_systemd gives the service
//! manager of a regular user, and the unit of the shell asks it for.

use std::io;
use std::os::fd::OwnedFd;
use std::time::Duration;

use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};

/// Even a console that loses 10 % of its battery in an hour of sleep has half of
/// what it had left when the alarm rings.
const PER_PERCENT: Duration = Duration::from_mins(3);

/// How long a console with `percent` of its battery left sleeps before it looks at
/// it.
pub fn check_after(percent: u8) -> Duration {
    PER_PERCENT * u32::from(percent.max(1))
}

pub struct BatteryAlarm(OwnedFd);

impl BatteryAlarm {
    /// Fails without `CAP_WAKE_ALARM`. On a machine whose clock cannot wake it, the alarm
    /// rings only once something else does.
    pub fn new() -> io::Result<Self> {
        Self::on(TimerfdClockId::BoottimeAlarm)
    }

    pub(crate) fn on(clock: TimerfdClockId) -> io::Result<Self> {
        let flags = TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC;
        Ok(Self(timerfd_create(clock, flags)?))
    }

    /// Rings once `after` has passed, and not when it was to ring before; none
    /// stops it.
    pub fn set(&self, after: Option<Duration>) -> io::Result<()> {
        let after = after.unwrap_or_default();
        let once = Itimerspec {
            it_interval: Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: after.try_into().map_err(io::Error::other)?,
        };
        timerfd_settime(&self.0, TimerfdTimerFlags::empty(), &once)?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn remaining_minutes(&self) -> io::Result<i64> {
        Ok(rustix::time::timerfd_gettime(&self.0)?.it_value.tv_sec / 60)
    }

    /// Whether it rang since it was set.
    pub fn rang(&self) -> bool {
        rustix::io::read(&self.0, &mut [0; 8]).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn it_rings_once_and_not_after_it_is_set_again_or_stopped() -> TestResult {
        let alarm = BatteryAlarm::on(TimerfdClockId::Boottime)?;
        let soon = Some(Duration::from_millis(1));
        let wait = || std::thread::sleep(Duration::from_millis(20));
        assert!(!alarm.rang());
        alarm.set(soon)?;
        wait();
        assert!(alarm.rang());
        assert!(!alarm.rang());
        for next in [Some(check_after(1)), None] {
            alarm.set(soon)?;
            wait();
            alarm.set(next)?;
            assert!(!alarm.rang(), "{next:?}");
        }
        Ok(())
    }

    #[test]
    fn an_emptier_battery_is_looked_at_sooner() {
        assert_eq!(check_after(100), Duration::from_hours(5));
        assert_eq!(check_after(3), Duration::from_mins(9));
        assert_eq!(check_after(0), check_after(1), "none would stop the alarm");
    }
}
