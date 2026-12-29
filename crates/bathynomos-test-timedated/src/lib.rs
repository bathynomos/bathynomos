//! A fake systemd-timedated, for the shell's tests. Test support only: no
//! product binary depends on it.
//!
//! It serves the `Timezone` property of `org.freedesktop.timedate1`, UTC at
//! first as on a new console, and announces its changes. `SetTimezone` refuses
//! a zone the system does not have. `SetTime` is recorded: the clock of the
//! machine stays as it is. With [`FakeTimedated::with_network_time`], systemd
//! starts and stops a fake systemd-timesyncd, and `SetTime` is refused while
//! it runs.

use std::path::Path;

use async_io::block_on;
use zbus::OwnedObjectPath;
use zbus::connection::{Builder, Connection};
use zbus::fdo;
use zbus::object_server::SignalEmitter;

const BUS_NAME: &str = "org.freedesktop.timedate1";
const PATH: &str = "/org/freedesktop/timedate1";
const TIMESYNCD_NAME: &str = "org.freedesktop.timesync1";
const TIMESYNCD_PATH: &str = "/org/freedesktop/timesync1";
const TIMESYNCD_UNIT: &str = "systemd-timesyncd.service";
const SYSTEMD_NAME: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const ZONES: &str = "/usr/share/zoneinfo";

struct Timedated {
    timezone: String,
    times: Vec<i64>,
    network_time: bool,
}

#[zbus::interface(name = "org.freedesktop.timedate1")]
impl Timedated {
    #[zbus(property)]
    fn timezone(&self) -> String {
        self.timezone.clone()
    }

    #[zbus(property, name = "NTP")]
    fn ntp(&self) -> bool {
        self.network_time
    }

    async fn set_timezone(
        &mut self,
        timezone: String,
        _interactive: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        if !Path::new(ZONES).join(&timezone).is_file() {
            return Err(fdo::Error::InvalidArgs(format!(
                "Invalid or not installed time zone '{timezone}'"
            )));
        }
        self.timezone = timezone;
        self.timezone_changed(&emitter).await?;
        Ok(())
    }

    fn set_time(&mut self, usec_utc: i64, relative: bool, _interactive: bool) -> fdo::Result<()> {
        if self.network_time {
            return Err(fdo::Error::Failed(
                "Automatic time synchronization is enabled".into(),
            ));
        }
        if relative {
            return Err(fdo::Error::NotSupported("a relative time".into()));
        }
        if usec_utc <= 0 {
            return Err(fdo::Error::InvalidArgs("Invalid absolute time".into()));
        }
        self.times.push(usec_utc);
        Ok(())
    }
}

/// What timesyncd tells of the last answer: leap, version, mode, stratum,
/// precision, root delay and dispersion, reference, the four times, whether it
/// was far from those before it, packets and jitter.
type NtpMessage = (
    u32,
    u32,
    u32,
    u32,
    i32,
    u64,
    u64,
    Vec<u8>,
    u64,
    u64,
    u64,
    u64,
    bool,
    u64,
    u64,
);

#[derive(Default)]
struct Timesyncd {
    /// 0 before the first answer.
    stratum: u32,
}

#[zbus::interface(name = "org.freedesktop.timesync1.Manager")]
impl Timesyncd {
    #[zbus(property, name = "NTPMessage")]
    fn ntp_message(&self) -> NtpMessage {
        (
            0,
            4,
            4,
            self.stratum,
            0,
            0,
            0,
            vec![0; 4],
            0,
            0,
            0,
            0,
            false,
            0,
            0,
        )
    }
}

/// Has timesyncd run anew, before any answer, or stop.
async fn run_timesyncd(bus: &zbus::Connection, runs: bool) -> zbus::Result<()> {
    let server = bus.object_server();
    let timedated = server.interface::<_, Timedated>(PATH).await?;
    let ran = std::mem::replace(&mut timedated.get_mut().await.network_time, runs);
    if ran {
        bus.release_name(TIMESYNCD_NAME).await?;
        server.remove::<Timesyncd, _>(TIMESYNCD_PATH).await?;
    }
    if runs {
        server.at(TIMESYNCD_PATH, Timesyncd::default()).await?;
        bus.request_name(TIMESYNCD_NAME).await?;
    }
    Ok(())
}

/// systemd's manager, for the unit of timesyncd alone.
#[derive(Default)]
struct Systemd {
    jobs: u32,
}

impl Systemd {
    /// Has timesyncd run anew or stop, and tells that the job has ended.
    async fn job(
        &mut self,
        unit: String,
        runs: bool,
        emitter: &SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        if unit != TIMESYNCD_UNIT {
            return Err(fdo::Error::Failed(format!("Unit {unit} not found.")));
        }
        run_timesyncd(emitter.connection(), runs).await?;
        self.jobs += 1;
        let job = OwnedObjectPath::try_from(format!("{SYSTEMD_PATH}/job/{}", self.jobs))
            .map_err(|error| fdo::Error::Failed(error.to_string()))?;
        Self::job_removed(emitter, self.jobs, job.clone(), unit, "done".into()).await?;
        Ok(job)
    }
}

#[zbus::interface(name = "org.freedesktop.systemd1.Manager")]
impl Systemd {
    fn subscribe(&self) {}

    async fn restart_unit(
        &mut self,
        unit: String,
        _mode: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        self.job(unit, true, &emitter).await
    }

    async fn stop_unit(
        &mut self,
        unit: String,
        _mode: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<OwnedObjectPath> {
        self.job(unit, false, &emitter).await
    }

    #[zbus(signal)]
    async fn job_removed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        job: OwnedObjectPath,
        unit: String,
        result: String,
    ) -> zbus::Result<()>;
}

/// timedated on a private bus, gone when dropped.
pub struct FakeTimedated {
    connection: Connection,
}

impl FakeTimedated {
    /// Serves the bus at `address`.
    pub fn start(address: &str) -> zbus::Result<Self> {
        let timedated = Timedated {
            timezone: "UTC".into(),
            times: Vec::new(),
            network_time: false,
        };
        let connection = Builder::address(address)
            .serve_at(PATH, timedated)
            .name(BUS_NAME)
            .build();
        let connection = block_on(connection)?;
        Ok(Self { connection })
    }

    /// As [`Self::start`], with a systemd that starts and stops timesyncd.
    pub fn with_network_time(address: &str) -> zbus::Result<Self> {
        let fake = Self::start(address)?;
        block_on(async {
            let server = fake.connection.object_server();
            server.at(SYSTEMD_PATH, Systemd::default()).await?;
            fake.connection.request_name(SYSTEMD_NAME).await
        })?;
        Ok(fake)
    }

    /// Has timesyncd run or not, as systemd does.
    pub fn follow_network(&self, follow: bool) -> zbus::Result<()> {
        block_on(run_timesyncd(&self.connection, follow))
    }

    /// Whether timesyncd runs.
    pub fn follows_network(&self) -> zbus::Result<bool> {
        block_on(async {
            let server = self.connection.object_server();
            let timedated = server.interface::<_, Timedated>(PATH).await?;
            let runs = timedated.get().await.network_time;
            Ok(runs)
        })
    }

    /// A time server answers timesyncd, which takes its time.
    pub fn time_server_answers(&self) -> zbus::Result<()> {
        block_on(async {
            let server = self.connection.object_server();
            let timesyncd = server.interface::<_, Timesyncd>(TIMESYNCD_PATH).await?;
            timesyncd.get_mut().await.stratum = 2;
            timesyncd
                .get()
                .await
                .n_t_p_message_changed(timesyncd.signal_emitter())
                .await
        })
    }

    /// Changes the time zone, as another client than the shell does.
    pub fn set_time_zone(&self, id: &str) -> zbus::Result<()> {
        block_on(async {
            let server = self.connection.object_server();
            let timedated = server.interface::<_, Timedated>(PATH).await?;
            timedated.get_mut().await.timezone = id.to_owned();
            timedated
                .get()
                .await
                .timezone_changed(timedated.signal_emitter())
                .await
        })
    }

    /// The times set so far, in microseconds since the Unix epoch.
    pub fn times(&self) -> zbus::Result<Vec<i64>> {
        block_on(async {
            let server = self.connection.object_server();
            let timedated = server.interface::<_, Timedated>(PATH).await?;
            let times = timedated.get().await.times.clone();
            Ok(times)
        })
    }
}
