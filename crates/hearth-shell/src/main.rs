//! hearth-shell: the home screen and quick access process of Hearth.
//!
//! The Qt event loop runs on the main thread, where the state machine
//! lives; the game supervisor runs on its own thread and reports back
//! through the Qt event loop.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::thread;

use anyhow::{Context, anyhow};
use clap::Parser;
use cxx_qt::CxxQtThread;
use cxx_qt_lib::QGuiApplication;
use futures_util::future::{self, Either};
use hearth_games::{Engines, Games, ProfileId};
use hearth_library::{Catalogues, HearthApps, Profile};
use hearth_shell::bridge::host::Host;
use hearth_shell::catalogues;
use hearth_shell::controller::{Services, ShellController};
use hearth_shell::covers::Covers;
use hearth_shell::first_boot::Step;
use hearth_shell::importer::{Finds, Importer};
use hearth_shell::installation::Found;
use hearth_shell::installers::{Fetchers, Installers, Preparers, Stores, Unpackers};
use hearth_shell::language;
use hearth_shell::library::Library;
use hearth_shell::logind::Inhibit;
use hearth_shell::paths::{AVATARS_DIR, CATALOG_DIR, HEARTH_APPS_DIR, Paths};
use hearth_shell::profiles;
use hearth_shell::recipes::{self, Recipes};
use hearth_shell::settings::Settings;
use hearth_shell::state::{Input, Shell};
use hearth_shell::stores;
use hearth_shell::supervisor::{Command, Supervisor};
use hearth_shell::transfers::Transfers;
use hearth_shell::{
    audio, backlight, clock, drives, first_boot, installation, logind, machine, sounds, storage,
    updates, upower,
};
use hearth_system::{journal, service};
use hearth_wireless::{bluetooth, network};
use tracing::{error, info, warn};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// Player data: the library and saves.
    #[arg(long, value_name = "DIR", default_value = "/var/lib/hearth")]
    data_dir: PathBuf,

    /// Catalog files that name games.
    #[arg(long, value_name = "DIR", default_value = CATALOG_DIR)]
    catalog: PathBuf,

    /// Pictures that profiles have.
    #[arg(long, value_name = "DIR", default_value = AVATARS_DIR)]
    avatars: PathBuf,

    /// The program that reads discs.
    #[arg(long, value_name = "FILE", default_value = hearth_library::DISC_READER)]
    disc_reader: PathBuf,

    /// The list of Hearth's own apps, with its keys.
    #[arg(long, value_name = "DIR", default_value = HEARTH_APPS_DIR)]
    hearth_apps: PathBuf,

    /// Engine manifests.
    #[arg(long, value_name = "DIR", default_value = hearth_games::ENGINES_DIR)]
    engines: PathBuf,

    /// Where the system looks for updates: a link that the shell makes to the
    /// USB drive that holds one.
    #[arg(long, value_name = "LINK", default_value = updates::SOURCE)]
    updates: PathBuf,

    /// The kernel command line, which tells the installation medium.
    #[arg(long, value_name = "FILE", default_value = installation::KERNEL_COMMAND_LINE)]
    kernel_command_line: PathBuf,

    /// What the installer shares with the unit that installs the system.
    #[arg(long, value_name = "DIR", default_value = installation::DIRECTORY)]
    installation: PathBuf,
}

fn main() -> ExitCode {
    journal::init();
    match run(Cli::parse()) {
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

fn run(cli: Cli) -> anyhow::Result<i32> {
    let mut paths = Paths::new(
        cli.engines,
        cli.catalog,
        cli.disc_reader,
        cli.hearth_apps,
        cli.avatars,
        &cli.data_dir,
    );
    let installs = installation::is_offered(&cli.kernel_command_line)
        .context("cannot read the kernel command line")?;
    if installs {
        paths.first_boot = installation::first_boot_record(&cli.installation);
    }
    let avatars = paths.avatars.clone();
    let settings = Settings::load(&paths.settings);

    // The supervisor thread opens the library and connects to systemd while
    // Qt starts and shows the boot scene.
    let (commands, receiver) = async_channel::unbounded::<Command>();
    let (volume, volumes) = audio::channel();
    let (brightness, brightnesses) = async_channel::unbounded();
    let (power, power_commands) = async_channel::unbounded();
    let (language_choice, languages) = async_channel::unbounded();
    let (clock, clock_commands) = async_channel::unbounded();
    let (bluetooth, bluetooth_commands) = async_channel::unbounded();
    let (network, network_commands) = async_channel::unbounded();
    let (importer, imports) = async_channel::unbounded();
    let (storage, storage_commands) = async_channel::unbounded();
    let (transfers, orders) = async_channel::unbounded();
    let (recipes, recipe_commands) = async_channel::unbounded();
    let (catalogues, catalogue_commands) = async_channel::unbounded();
    let (stores, store_commands) = async_channel::unbounded();
    let (updates, update_commands) = async_channel::unbounded();
    let (installer, disks) = async_channel::unbounded();
    let under_way = installer.clone();
    let finds = Finds::default();
    let supervised = settings.clone();
    let update_files = updates::Files {
        source: cli.updates,
        record: paths.update.clone(),
    };
    let covers = Covers::new(finds.clone());
    let opened_covers = covers.clone();
    let (bound, controller_ready) = mpsc::sync_channel::<CxxQtThread<ShellController>>(1);
    let supervisor = thread::Builder::new()
        .name("supervisor".into())
        .spawn(move || {
            async_io::block_on(async move {
                let (opened, language, installation) =
                    future::join3(open(&paths), language::current(), async {
                        if installs {
                            Some(installation::found().await)
                        } else {
                            None
                        }
                    })
                    .await;
                let Ok(qt_thread) = controller_ready.recv() else {
                    return;
                };
                let Opened {
                    engines,
                    games,
                    store,
                    catalogues,
                    library,
                    profiles,
                    player,
                    first_step,
                } = match opened {
                    Ok(opened) => opened,
                    Err(error) => {
                        error!("{error:#}");
                        if qt_thread.queue(ShellController::start_failed).is_err() {
                            warn!("the library failed to open after the shell closed");
                        }
                        return;
                    }
                };
                info!(games = library.len(), "library opened");
                opened_covers.open(Arc::clone(&store));
                let report = move |input| {
                    if qt_thread
                        .queue(move |controller| controller.handle_now(input))
                        .is_err()
                    {
                        warn!("a report arrived after the shell closed");
                    }
                };
                match language {
                    Ok(language) => report(Input::Language(language)),
                    Err(error) => error!(%error, "cannot read the system locale"),
                }
                if let Some(found) = installation {
                    if let Found::UnderWay(disk) = &found
                        && under_way.try_send(disk.clone()).is_err()
                    {
                        error!("nothing follows the installation");
                    }
                    report(Input::Installer(found));
                } else if let Some(step) = first_step {
                    report(Input::FirstBoot(step));
                }
                report(Input::LibraryOpened {
                    library: library.clone(),
                    profiles,
                    current: player,
                });
                let sound_report = report.clone();
                let audio = audio::follow(volumes, move |event| {
                    sound_report(match event {
                        audio::Event::Volume(volume) => Input::Volume(volume),
                        audio::Event::Output(output) => Input::SoundOutput(output),
                    });
                });
                if let Err(error) = audio {
                    error!(%error, "cannot follow the sound output");
                }
                let update_report = report.clone();
                if let Err(error) = updates::start(update_files, update_commands, move |update| {
                    update_report(Input::Update(update));
                }) {
                    error!(%error, "cannot update the system");
                }
                let stay_awake = || {
                    async_io::block_on(logind::inhibit(Inhibit::Sleep)).inspect_err(
                        |error| warn!(%error, "the console may sleep while games are copied"),
                    )
                };
                let importer = Importer::new(
                    Arc::clone(&store),
                    library.systems().to_vec(),
                    finds.clone(),
                    games.engines_cache(),
                    report.clone(),
                    stay_awake,
                );
                let catalogue_finds = finds.clone();
                let recipe_finds = finds.clone();
                let carried = Transfers::new(
                    Arc::clone(&store),
                    Recipes::new(Arc::clone(&store), finds, report.clone()),
                    report.clone(),
                    stay_awake,
                );
                let recipe_store = Arc::clone(&store);
                let recipe_report = report.clone();
                let catalogue_report = report.clone();
                let account_store = Arc::clone(&store);
                let account_report = report.clone();
                let fetchers = Fetchers(games.clone());
                let language_report = report.clone();
                let language_answer = report.clone();
                let language_games = games.clone();
                let clock_answer = report.clone();
                let zone_report = report.clone();
                let followed = if installs {
                    drives::Kind::Installable
                } else {
                    drives::Kind::Player
                };
                let install_report = report.clone();
                let (recovered, recovery) = async_channel::bounded::<()>(1);
                let bluetooth_report = report.clone();
                let network_report = report.clone();
                let network_time_report = report.clone();
                let storage_report = report.clone();
                let (holds, held) = async_channel::unbounded();
                let storage = storage::Storage {
                    library: Arc::clone(&store),
                    systems: library.systems().into(),
                    holds,
                    open_drive: drives::open_root,
                };
                let follow_system = future::join5(
                    future::join3(
                        logind::serve(power_commands, report.clone()),
                        logind::watch_power(report.clone()),
                        logind::watch_lid(report.clone()),
                    ),
                    future::join3(
                        backlight::serve(brightnesses, report.clone()),
                        upower::watch(report.clone()),
                        machine::watch(engines.clone(), report.clone()),
                    ),
                    future::join(
                        language::serve(languages, language_games, move |language, taken| {
                            language_answer(Input::LanguageAnswered { language, taken });
                        }),
                        language::watch(move |language| language_report(Input::Language(language))),
                    ),
                    future::join3(
                        clock::serve(clock_commands, move |command, taken| {
                            clock_answer(Input::ClockAnswered { command, taken });
                        }),
                        clock::watch(move |zone| zone_report(Input::TimeZone(zone))),
                        clock::watch_network_time(move |set| {
                            network_time_report(Input::NetworkTime(set));
                        }),
                    ),
                    future::join4(
                        future::join(
                            async {
                                // An installation of a shell before this one may still write.
                                let _ = recovery.recv().await;
                                future::join5(
                                    importer.serve(imports),
                                    carried.serve(orders),
                                    recipes::serve(
                                        recipe_store,
                                        recipe_finds,
                                        recipe_commands,
                                        recipe_report,
                                    ),
                                    async {
                                        if let Some(kept) = catalogues {
                                            catalogues::serve(
                                                kept,
                                                fetchers,
                                                catalogue_finds,
                                                catalogue_commands,
                                                catalogue_report,
                                            )
                                            .await;
                                        }
                                    },
                                    stores::serve(account_store, store_commands, account_report),
                                )
                                .await;
                            },
                            storage::serve(storage, storage_commands, move |report| {
                                storage_report(Input::Storage(report))
                            }),
                        ),
                        future::join(
                            installation::serve(cli.installation, disks, move |report| {
                                install_report(Input::Installation(report));
                            }),
                            drives::follow(followed, held, report.clone()),
                        ),
                        bluetooth::serve(bluetooth_commands, move |event| {
                            bluetooth_report(Input::Bluetooth(event));
                        }),
                        network::serve(network_commands, move |event| {
                            network_report(Input::Network(event));
                        }),
                    ),
                );
                let mut supervisor =
                    Supervisor::new(games, store, engines, paths, supervised, report);
                // The system is followed for as long as the supervisor serves.
                let served = Box::pin(async move {
                    supervisor.recover(&library, player).await;
                    drop(recovered);
                    supervisor.run(receiver).await;
                });
                if let Either::Right((_, served)) =
                    future::select(served, Box::pin(follow_system)).await
                {
                    served.await;
                }
            });
        })
        .context("cannot start the supervisor thread")?;

    hearth_shell::bridge::init();
    let mut app = QGuiApplication::new();
    let shell = Shell::new(settings);
    let services = Services {
        supervisor: commands,
        power,
        volume,
        sounds: sounds::play().context("cannot start the interface sounds")?,
        brightness,
        language: language_choice,
        clock,
        importer,
        recipes,
        storage,
        transfers,
        catalogues,
        stores,
        // Nothing keeps the devices of a home yet: Settings does not show them.
        home_devices: async_channel::unbounded().0,
        updates,
        installer,
        bluetooth,
        network,
    };
    let controller = ShellController::create(shell, services, avatars);
    let mut host = Host::bind(controller, covers)?;
    let qt_thread = host
        .qt_thread()
        .ok_or_else(|| anyhow!("the shell controller is gone"))?;
    bound
        .send(qt_thread)
        .map_err(|_| anyhow!("the supervisor thread ended"))?;

    if let Some(interval_ms) = service::watchdog_interval_ms() {
        host.start_watchdog(interval_ms);
        info!(interval_ms, "watchdog enabled");
    }
    host.load()?;
    let code = match app.as_mut() {
        Some(app) => app.exec(),
        None => return Err(anyhow!("the Qt application could not be created")),
    };
    drop(host);
    if supervisor.join().is_err() {
        error!("the supervisor thread failed");
    }
    Ok(code)
}

/// What the supervisor works with, and what the interface starts with.
struct Opened {
    engines: Engines,
    games: Games,
    store: Arc<hearth_library::Library>,
    /// The console does without them if they cannot be read.
    catalogues: Option<Catalogues>,
    library: Library,
    profiles: Vec<Profile>,
    player: ProfileId,
    first_step: Option<Step>,
}

/// Loads the engines, opens the library and connects to systemd: without
/// them the shell has nothing to offer. Reads the games, the profiles
/// with the current one's history, and the first boot's record.
async fn open(paths: &Paths) -> anyhow::Result<Opened> {
    let engines = Engines::load(&paths.engines)
        .with_context(|| format!("cannot load the engines in {}", paths.engines.display()))?;
    let (data, catalog) = (paths.data.clone(), paths.catalog.clone());
    let disc_reader = paths.disc_reader.clone();
    let hearth_apps = paths.hearth_apps.clone();
    let store = blocking::unblock(move || {
        let store = hearth_library::Library::open(&data, &catalog, &disc_reader)?;
        Ok::<_, hearth_library::Error>(match open_hearth_apps(&hearth_apps, &data) {
            Some(apps) => store.with_hearth_apps(apps),
            None => store,
        })
    })
    .await
    .with_context(|| format!("cannot open the library in {}", paths.data.display()))?;
    let games = Games::connect(&paths.data)
        .await
        .context("cannot reach systemd")?;
    let store = store
        .with_fetcher(Fetchers(games.clone()))
        .with_unpacker(Unpackers(games.clone()));
    let store = match Preparers::new(games.clone(), &engines) {
        Some(preparers) => store.with_preparer(preparers),
        None => store,
    };
    let store = match Stores::new(games.clone(), &engines) {
        Some(stores) => store.with_stores(stores),
        None => store,
    };
    let store = Arc::new(match Installers::new(games.clone(), &engines) {
        Some(installers) => store.with_installers(installers),
        None => store,
    });
    let reader = Arc::clone(&store);
    let shelf = paths.data.join("catalogues");
    let catalogues = blocking::unblock(move || Catalogues::open(&shelf))
        .await
        .inspect_err(|error| error!(%error, "cannot open the catalogues"))
        .ok();
    let ((profiles, player), titles, stores) = blocking::unblock(move || {
        let profiles = profiles::open(&reader)?;
        Ok::<_, hearth_library::Error>((profiles, reader.games()?, reader.stores()?))
    })
    .await
    .context("cannot read the library")?;
    Ok(Opened {
        library: Library::playable(titles, player.history, &engines).with_stores(stores),
        profiles,
        player: player.profile,
        engines,
        games,
        store,
        catalogues,
        first_step: first_boot::first_step(&paths.first_boot),
    })
}

/// Hearth's own apps by the list of the image in `shipped`, or a newer one kept
/// with the player's `data`; none without one. The console does without them.
fn open_hearth_apps(shipped: &Path, data: &Path) -> Option<HearthApps> {
    let keyring = shipped.join("keyring.pgp");
    HearthApps::open(shipped, &keyring, &data.join("hearth-apps"))
        .inspect_err(|error| error!(%error, "cannot open the list of Hearth's apps"))
        .ok()?
}
