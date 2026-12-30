//! The service that runs: what its parts share, and what it answers the terminal.

use std::io;
use std::path::{self, Path};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::thread;
use std::time::Duration;

use bathynomos_book_files::{BookReader, naming};
use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_peer::{Device, DeviceKind, PairingFailure, Player, StoreResult};
use tracing::{error, info};

use crate::books::{Books, Covers};
use crate::control::{self, Answer, Connection, Request, Status};
use crate::disk;
use crate::member::{Member, Place, Step, Work};
use crate::settings::{Settings, Size};
use crate::shelf::Shelf;
use crate::store::{HomeDevice, HomeStore, Reader};

/// The version of the program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// This program itself, which reads the discs and the books: it runs
/// [`bathynomos_game_files::read_disc`] and [`bathynomos_book_files::read_confined`] when their
/// arguments ask for it. An update that replaces its file changes nothing for one that runs.
const THIS_PROGRAM: &str = "/proc/self/exe";

/// How long another device may take to find the service, once a person asked for it.
const PAIRING: Duration = Duration::from_secs(10 * 60);

/// Before a directory of games or of books that could not be read is looked at again.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// Why a service cannot start.
#[derive(Debug, thiserror::Error)]
pub enum Unable {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("cannot open the digests of the directory of games: {0}")]
    Shelf(#[from] crate::shelf::Error),
    #[error("cannot open what the service keeps: {0}")]
    Store(#[from] bathynomos_peer::StoreError),
}

/// A service with the settings it was started with. Clones speak of the same one.
#[derive(Clone)]
pub struct Service(Arc<Parts>);

struct Parts {
    settings: Settings,
    store: Arc<HomeStore>,
    books: Option<Arc<Books>>,
    member: Member,
    /// Held by the command that pairs.
    pairing: Mutex<()>,
}

/// What the command that pairs waits for.
enum Heard {
    Step(Step),
    /// The person compared the digits.
    Compared(bool),
    /// The command ended.
    Left,
}

impl Service {
    /// The service of `settings`, once they are prepared, and its work on the network.
    pub fn new(settings: Settings) -> Result<(Self, Work), Unable> {
        let settings = Settings {
            data: path::absolute(&settings.data)?,
            games: settings.games.map(path::absolute).transpose()?,
            books: settings.books.map(path::absolute).transpose()?,
            ..settings
        };
        let shelf = match &settings.games {
            Some(games) => {
                let disc_reader = Path::new(THIS_PROGRAM);
                Some(Shelf::open(games, &settings.data, disc_reader)?)
            }
            None => None,
        };
        let Size(history_limit) = settings.history_limit;
        let store = Arc::new(HomeStore::open(&settings.data, shelf, history_limit)?);
        let books = match &settings.books {
            Some(books) => {
                let reader = BookReader {
                    program: Path::new(THIS_PROGRAM),
                };
                let read_book = move |task, file, interrupt: &Interrupt| {
                    reader.about(task, file, |time| interrupt.wait(time).is_some())
                };
                let read_cover = move |file| {
                    reader.cover(file, |time| {
                        thread::sleep(time);
                        false
                    })
                };
                let covers = Covers::open(&settings.data, Box::new(read_cover))?;
                let database = store.database();
                let books = Books::new(books, Box::new(read_book), database, covers);
                Some(Arc::new(books))
            }
            None => None,
        };
        let place = Place::everywhere(settings.name.clone(), settings.allow.clone());
        let (member, work) = Member::new(store.clone(), books.clone(), place);
        let service = Self(Arc::new(Parts {
            settings,
            store,
            books,
            member,
            pairing: Mutex::default(),
        }));
        service.announce();
        service.watch_games()?;
        service.watch_books()?;
        Ok((service, work))
    }

    /// Follows the games of the service for as long as the process lives: those of the
    /// directory that its owner names, and those of its own whose files changed.
    fn watch_games(&self) -> io::Result<()> {
        let service = self.clone();
        thread::Builder::new()
            .name("doubtful".to_owned())
            .spawn(move || {
                service.telling_of_games(|store| {
                    store.check_doubtful();
                    Ok(())
                });
            })?;
        if self.0.settings.games.is_none() {
            return Ok(());
        }
        let service = self.clone();
        let look = move || {
            let interrupt = Interrupt::new();
            loop {
                let next = service.telling_of_games(|store| store.look(&interrupt));
                thread::sleep(next.flatten().unwrap_or(LOOK_AGAIN));
            }
        };
        thread::Builder::new()
            .name("games".to_owned())
            .spawn(look)?;
        Ok(())
    }

    /// Follows the books of the directory that the owner names, for as long as the process lives.
    fn watch_books(&self) -> io::Result<()> {
        if self.0.books.is_none() {
            return Ok(());
        }
        let service = self.clone();
        let look = move || {
            let interrupt = Interrupt::new();
            while let Some(books) = &service.0.books {
                let next = books.look(&interrupt).unwrap_or_else(|error| {
                    error!(%error, "cannot look at the books");
                    None
                });
                thread::sleep(next.unwrap_or(LOOK_AGAIN));
            }
        };
        thread::Builder::new()
            .name("books".to_owned())
            .spawn(look)?;
        Ok(())
    }

    /// Runs `change` on the store, and tells the others if they are to see other games.
    fn telling_of_games<T>(&self, change: impl FnOnce(&HomeStore) -> StoreResult<T>) -> Option<T> {
        let store = &self.0.store;
        let changed = || -> StoreResult<(T, bool)> {
            let before = store.list_revision()?;
            let changed = change(store)?;
            Ok((changed, store.list_revision()? != before))
        };
        match changed() {
            Ok((changed, is_new)) => {
                if is_new {
                    self.0.member.games_changed();
                }
                Some(changed)
            }
            Err(error) => {
                error!(%error, "cannot look at the games");
                None
            }
        }
    }

    /// Answers a command of the terminal.
    pub fn answer(&self, mut connection: Connection, request: Request) -> io::Result<()> {
        let answer = match request {
            Request::Status => self.status().map(Answer::Status).unwrap_or_else(|error| {
                let data = self.0.settings.data.display();
                failed(format!("Cannot read the room left in {data}: {error}"))
            }),
            Request::Pair { kind } => return self.pair(connection, kind),
            Request::Compared { .. } => failed("Nothing is being paired."),
            Request::Devices => match self.devices() {
                Ok(devices) => Answer::Devices { devices },
                Err(error) => failed(format!("Cannot read who reads on them: {error}.")),
            },
            Request::ChooseReader { device, player } => self.choose_reader(&device, &player),
            Request::Books => return self.tell_books(connection),
            Request::Remove { device } => self.remove(&device),
        };
        connection.send(&answer)
    }

    fn status(&self) -> io::Result<Status> {
        let settings = &self.0.settings;
        Ok(Status {
            version: VERSION.to_owned(),
            name: settings.name.to_string(),
            data: settings.data.clone(),
            room: disk::room(&settings.data, disk::RESERVE)?,
            games: settings.games.clone(),
            books: self.0.books.as_ref().map(|books| {
                let list = books.list();
                control::Books {
                    directory: books.directory().to_owned(),
                    count: list.books.len(),
                    refused: list.refused.map(|why| why.to_string()),
                }
            }),
            port: self.0.member.port(),
            networks: settings.allow.iter().map(ToString::to_string).collect(),
        })
    }

    fn tell_books(&self, mut connection: Connection) -> io::Result<()> {
        let Some(books) = &self.0.books else {
            return connection.send(&failed(
                "This service has no directory of books: --books names one.",
            ));
        };
        let list = books.list();
        if let Some(why) = list.refused {
            return connection.send(&failed(format!("No book can be read: {why}.")));
        }
        for series in list.series.iter() {
            let heading = &series.heading;
            connection.send(&Answer::Series(control::Series {
                title: heading.title.clone(),
                edition: heading.edition.clone(),
                shelf: series.shelf,
                authors: heading.authors.clone(),
                year: heading.year,
            }))?;
            for volume in &series.books {
                let book = list.books.get(volume.index);
                let file = book.and_then(|book| book.files.first());
                connection.send(&Answer::Book(control::Book {
                    path: file.map_or_else(String::new, |file| file.path.display().to_string()),
                    number: volume.name.number.clone(),
                    is_chapter: volume.name.kind == naming::Kind::Chapter,
                    title: volume.name.title.clone(),
                }))?;
            }
        }
        connection.send(&Answer::NoMoreBooks)
    }

    fn devices(&self) -> StoreResult<Vec<control::Device>> {
        let online = self.0.member.online();
        let readers = self.0.store.chosen_readers()?;
        let has_several = self.0.store.readers()?.len() > 1;
        let devices = self.0.store.home_devices().into_iter();
        Ok(devices
            .map(
                |HomeDevice {
                     device,
                     is_undecided,
                 }| control::Device {
                    kind: device.kind,
                    key: device.key.to_string(),
                    is_connected: online.contains(&device.key),
                    is_undecided,
                    reader: readers
                        .get(&device.key)
                        .map(|reader| called(&reader.player)),
                    needs_a_reader: device.kind == DeviceKind::Application
                        && has_several
                        && !readers.contains_key(&device.key),
                    name: device.name,
                },
            )
            .collect())
    }

    /// The device of this name, or whose key begins so; else a sentence for the person at the
    /// terminal.
    fn device(&self, named: &str) -> Result<Device, String> {
        let known = self.0.store.home_devices().into_iter();
        let known: Vec<_> = known.map(|known| known.device).collect();
        let is_named = |device: &Device| device.name == named;
        let begins_so = |device: &Device| device.key.to_string().starts_with(named);
        match found(&known, named, is_named, begins_so)[..] {
            [device] => Ok(device.clone()),
            [] => Err(format!("No device of the home is called \"{named}\".")),
            _ => Err(format!(
                "Several devices are called \"{named}\": give the start of a key instead, as \
                 `devices` shows it."
            )),
        }
    }

    fn choose_reader(&self, device: &str, player: &str) -> Answer {
        let device = match self.device(device) {
            Ok(device) => device,
            Err(why) => return failed(why),
        };
        if device.kind != DeviceKind::Application {
            return failed(format!(
                "\"{}\" is no application: nobody reads the books of this service on it.",
                device.name
            ));
        }
        let known = match self.0.store.readers() {
            Ok(known) => known,
            Err(error) => return failed(format!("Cannot read the players: {error}.")),
        };
        let is_named = |reader: &Reader| called(&reader.player) == player;
        let begins_so = |reader: &Reader| {
            let mut ids = reader.player.ids.iter();
            ids.any(|id| id.to_string().starts_with(player))
        };
        let reader = match found(&known, player, is_named, begins_so)[..] {
            [reader] => reader,
            [] if known.is_empty() => {
                return failed("No player is known yet: a console of the home tells of them.");
            }
            [] => {
                return failed(format!(
                    "No player is called \"{player}\". There are {}.",
                    told(&known).join(", ")
                ));
            }
            _ => {
                return failed(format!(
                    "Several players are called \"{player}\": give the start of an id instead. \
                     There are {}.",
                    told(&known).join(", ")
                ));
            }
        };
        match self.0.store.choose_reader(&device.key, reader) {
            Ok(()) => Answer::Reads {
                device: device.name,
                player: called(&reader.player),
            },
            Err(error) => failed(format!("The reader stays the same: {error}.")),
        }
    }

    /// The players among whom to choose the reader of an application that was just paired.
    fn to_choose_among(&self, kind: DeviceKind) -> Vec<String> {
        if kind != DeviceKind::Application {
            return Vec::new();
        }
        match self.0.store.readers() {
            Ok(known) if known.len() > 1 => told(&known),
            Ok(_) => Vec::new(),
            Err(error) => {
                error!(%error, "cannot read the players");
                Vec::new()
            }
        }
    }

    fn remove(&self, named: &str) -> Answer {
        let device = match self.device(named) {
            Ok(device) => device,
            Err(why) => return failed(why),
        };
        match self.0.store.remove_device(&device.key) {
            Ok(kept) => {
                info!(name = device.name, "a device is taken out of the home");
                self.0.member.devices_changed();
                Answer::Removed {
                    name: device.name.clone(),
                    kept: kept.into_iter().map(|device| device.name).collect(),
                }
            }
            Err(error) => failed(format!("\"{}\" stays: {error}.", device.name)),
        }
    }

    /// Pairs with a console or an application, as the person at the terminal and the one who holds
    /// it agree.
    fn pair(&self, mut connection: Connection, kind: DeviceKind) -> io::Result<()> {
        let _turn = match self.0.pairing.try_lock() {
            Ok(turn) => turn,
            Err(TryLockError::Poisoned(poisoned)) => PoisonError::into_inner(poisoned),
            Err(TryLockError::WouldBlock) => {
                return connection.send(&failed("Another command is pairing a device."));
            }
        };
        if kind == DeviceKind::Console && self.0.store.has_a_console() {
            return connection.send(&failed(
                "This service is in a home that has a console: add the others from that one. To \
                 put the service in another home, take it out of this one first, in My devices on \
                 one of its consoles.",
            ));
        }
        let mut writer = connection.writer()?;
        connection.wait_for_a_person()?;
        let (sender, heard) = mpsc::channel();
        let steps = sender.clone();
        self.0.member.pair(kind, move |step| {
            // Nobody is left to hear it once the command ends.
            let _ = steps.send(Heard::Step(step));
        });
        // It ends with the connection.
        thread::Builder::new()
            .name("answers".to_owned())
            .spawn(move || {
                while let Ok(Some(Request::Compared { are_the_same })) = connection.receive() {
                    if sender.send(Heard::Compared(are_the_same)).is_err() {
                        return;
                    }
                }
                let _ = sender.send(Heard::Left);
            })?;
        let last = self.follow_pairing(&mut writer, &heard, kind);
        self.0.member.end_pairing();
        match last? {
            Some(last) => writer.send(&last),
            None => Ok(()),
        }
    }

    /// The last answer to the command that pairs, or `None` if it left.
    fn follow_pairing(
        &self,
        connection: &mut Connection,
        heard: &mpsc::Receiver<Heard>,
        kind: DeviceKind,
    ) -> io::Result<Option<Answer>> {
        connection.send(&Answer::Waiting)?;
        let mut shown = None;
        loop {
            let step = match heard.recv_timeout(PAIRING) {
                Ok(Heard::Step(step)) => step,
                Ok(Heard::Compared(are_the_same)) => {
                    if let Some(digits) = shown.take() {
                        self.0.member.answer_pairing(digits, are_the_same);
                    }
                    continue;
                }
                Ok(Heard::Left) => return Ok(None),
                Err(_) => return Ok(Some(failed("No device came. Try again."))),
            };
            return Ok(Some(match step {
                Step::Compare { digits, name } => {
                    shown = Some(digits);
                    let digits = digits.to_string();
                    connection.send(&Answer::Compare { digits, name })?;
                    continue;
                }
                Step::Paired { name } => Answer::Paired {
                    name,
                    players: self.to_choose_among(kind),
                },
                Step::NotKept => failed("The device cannot be kept: the log says why."),
                Step::Failed(why) => failed(match why {
                    PairingFailure::Different => {
                        "The digits are not the same on both: nothing was paired."
                    }
                    PairingFailure::Refused | PairingFailure::Lost | PairingFailure::NotFound => {
                        "The other device went away, or nobody answered on it in time. Try again."
                    }
                    PairingFailure::TooMany => {
                        "Devices began to pair and left, several times in a row. If that was not \
                         yours, someone else on the network tries to. Try again."
                    }
                    PairingFailure::SameKey => {
                        "Another service on the network is a copy of this one, keys included. \
                         Stop it first."
                    }
                }),
            }));
        }
    }

    /// Says in the log what the service was started with.
    fn announce(&self) {
        let Settings {
            data,
            games,
            books,
            name,
            history_limit,
            allow,
        } = &self.0.settings;
        info!(
            "bathynomos-home {VERSION}, \"{name}\", keeps its data in {}",
            data.display()
        );
        if let Some(games) = games {
            info!("reads the games of {}", games.display());
        }
        if let Some(books) = books {
            info!("reads the books of {}", books.display());
        }
        info!("earlier saves may take {history_limit}");
        if !allow.is_empty() {
            let allowed: Vec<_> = allow.iter().map(ToString::to_string).collect();
            info!(
                "answers these addresses besides the network of the home: {}",
                allowed.join(", ")
            );
        }
        if self.0.store.home_devices().is_empty() {
            info!(
                "in no home yet: `bathynomos-home pair` pairs it with a console, and with an \
                 application if `--application` is added"
            );
        }
    }
}

/// Those that a command names, or else those whose key begins as it says.
fn found<'a, T>(
    known: &'a [T],
    named: &str,
    is_named: impl Fn(&T) -> bool,
    begins_so: impl Fn(&T) -> bool,
) -> Vec<&'a T> {
    let found: Vec<_> = known.iter().filter(|it| is_named(it)).collect();
    if !found.is_empty() || named.is_empty() {
        return found;
    }
    known.iter().filter(|it| begins_so(it)).collect()
}

/// What the terminal calls a player.
fn called(player: &Player) -> String {
    let look = &player.look.value;
    match (&look.name, look.number) {
        (Some(name), _) => name.clone(),
        (None, Some(number)) => format!("Player {number}"),
        (None, None) => "Player".to_owned(),
    }
}

/// The players, each with the start of an id, since two can have the same name.
fn told(readers: &[Reader]) -> Vec<String> {
    /// Enough to tell the players of a home apart.
    const ID_SHOWN: usize = 8;
    let told = |Reader { player, .. }: &Reader| {
        let id = player.ids.first().map(ToString::to_string);
        let id: String = id.iter().flat_map(|id| id.chars().take(ID_SHOWN)).collect();
        format!("\"{}\" ({id})", called(player))
    };
    readers.iter().map(told).collect()
}

fn failed(reason: impl Into<String>) -> Answer {
    Answer::Failed {
        reason: reason.into(),
    }
}
