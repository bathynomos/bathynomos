//! bathynomos-self-test: the client that `bathynomos-self-test.service` starts before
//! the shell, on the self-test drive only.

use std::process::{self, ExitCode};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use anyhow::{Context, anyhow};
use async_io::block_on;
use bathynomos_self_test::bridge::controller::SelfTestController;
use bathynomos_self_test::state::{Input, Report};
use bathynomos_self_test::{outcomes, radios, sleep};
use bathynomos_shell_client::{Host, Translations, View};
use bathynomos_system::journal;
use cxx_qt::CxxQtThread;
use cxx_qt_lib::QGuiApplication;
use futures_util::future;
use tracing::error;

// `TRANSLATIONS`, every translation of the screens by its locale without the
// encoding, and `SOURCE`, the place there of the source text's.
include!(concat!(env!("OUT_DIR"), "/translations.rs"));

const VIEW: View = View {
    module: "BathynomOS.SelfTest",
    window: "SelfTestWindow",
};

/// Between two looks at the time.
const TICK: Duration = Duration::from_millis(100);
/// A program that shows no sign of life for twice this long hangs, as in a driver
/// that cannot draw. A slow machine takes a while to read it and to start. Twice,
/// because the clock of some machines goes on while they sleep, which ends one
/// wait as they wake.
const SILENT: Duration = Duration::from_secs(30);

fn main() -> ExitCode {
    journal::init();
    match run() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => {
            error!(code, "the event loop failed");
            ExitCode::FAILURE
        }
        Err(error) => {
            error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<i32> {
    let outcomes = outcomes::path().context("the unit gives no STATE_DIRECTORY")?;
    outcomes::write(&outcomes, &Report::default()).context("cannot write the outcomes")?;
    let (alive, signs) = mpsc::channel();
    thread::Builder::new()
        .name("watch".into())
        .spawn(move || watch(&signs))
        .context("cannot start the thread of the watch")?;
    let translations = Translations {
        all: TRANSLATIONS,
        source: SOURCE,
    };
    let language = block_on(translations.system_language()).unwrap_or_else(|error| {
        error!(%error, "cannot read the system locale");
        translations.source_language()
    });

    let sounds = bathynomos_sounds::play("bathynomos-self-test")?;
    bathynomos_self_test::bridge::init();
    let mut app = QGuiApplication::new();
    let (over, ended) = async_channel::unbounded();
    let (sleeps, asked) = async_channel::unbounded();
    let controller = SelfTestController::create(outcomes, sounds, over, sleeps);
    let host = Host::start(controller, VIEW, language)?;
    let qt_thread = host
        .qt_thread()
        .ok_or_else(|| anyhow!("the controller is gone"))?;
    let system_thread = qt_thread.clone();
    let tell = move |input| {
        // The controller goes with the program.
        let _ = system_thread.queue(move |controller| controller.handle(input));
    };
    thread::Builder::new()
        .name("system".into())
        .spawn(move || {
            let radios = radios::search(ended, |radio, reception| {
                tell(Input::Received(radio, reception));
            });
            block_on(future::join(radios, sleep::serve(asked, &tell)))
        })
        .context("cannot start the thread of the system")?;
    thread::Builder::new()
        .name("time".into())
        .spawn(move || tell_time(&qt_thread, &alive))
        .context("cannot start the thread of the time")?;
    Ok(app
        .as_mut()
        .ok_or_else(|| anyhow!("Qt did not start"))?
        .exec())
}

/// Tells the controller the time until it is gone, and the watch that the event
/// loop runs.
fn tell_time(controller: &CxxQtThread<SelfTestController>, alive: &Sender<()>) {
    loop {
        let alive = alive.clone();
        let queued = controller.queue(move |controller| {
            controller.handle(Input::Tick);
            // The watch lives as long as its senders.
            let _ = alive.send(());
        });
        if queued.is_err() {
            return;
        }
        thread::sleep(TICK);
    }
}

/// Ends a program that hangs, whose core dump tells where.
fn watch(alive: &Receiver<()>) {
    let mut silent = false;
    loop {
        match alive.recv_timeout(SILENT) {
            Ok(()) => silent = false,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) if silent => {
                error!("the program hangs");
                process::abort();
            }
            Err(RecvTimeoutError::Timeout) => silent = true,
        }
    }
}
