//! The covers that players share on SteamGridDB, for the game whose cover is being chosen.

use std::fs;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use bathynomos_prepare::fit_cover;
use bathynomos_steamgriddb::{Client, Cover, Error, Game, agent};
use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant,
};
use tempfile::TempDir;
use tracing::{error, warn};

use crate::bridge::ffi::{Covers, Obstacle};
use crate::home::home;
use crate::preparation::url_of;
use crate::told::told_to_window;

/// The roles of the model, `Qt::UserRole` and after.
const PREVIEW: i32 = 0x100;
const AUTHOR: i32 = 0x101;

pub const USER_AGENT: &str = concat!("BathynomOS/", env!("CARGO_PKG_VERSION"));

/// For one answer of the site.
pub const DEADLINE: Duration = Duration::from_secs(20);

/// How many small pictures come at the same time.
const FETCHERS: usize = 4;

pub struct CoversRust {
    /// What the site found has these names.
    pub(crate) games: QStringList,
    /// The one among them whose covers are shown, or -1.
    pub(crate) game: i32,
    pub(crate) looking: bool,
    /// A cover is on its way.
    pub(crate) taking: bool,
    pub(crate) obstacle: Obstacle,
    found: Vec<Game>,
    covers: Vec<Row>,
    /// The number of the last request for a list: the answers to those before it are late.
    lists: Arc<AtomicU64>,
    /// That of the last request for a cover.
    takes: Arc<AtomicU64>,
    /// The small pictures of these covers.
    previews: Option<TempDir>,
    /// The covers taken, which the games use until the app is closed.
    taken: Option<TempDir>,
}

struct Row {
    cover: Cover,
    preview: Option<PathBuf>,
}

impl Default for CoversRust {
    fn default() -> Self {
        Self {
            games: QStringList::default(),
            game: -1,
            looking: false,
            taking: false,
            obstacle: Obstacle::None,
            found: Vec::new(),
            covers: Vec::new(),
            lists: Arc::default(),
            takes: Arc::default(),
            previews: None,
            taken: None,
        }
    }
}

/// What a thread tells the window.
enum Told {
    /// The games found, and the one that was likely meant.
    Games(Vec<Game>, usize),
    Covers(Vec<Cover>),
    Preview(usize, PathBuf),
    Taken(PathBuf),
    Failed(Obstacle),
}

/// What a thread needs to answer one request.
struct Request {
    number: u64,
    last: Arc<AtomicU64>,
    window: CxxQtThread<Covers>,
    /// Where pictures go. It goes with the window, whatever this still writes.
    folder: PathBuf,
    client: Client,
}

impl Request {
    /// Whether the player went on to something else.
    fn is_late(&self) -> bool {
        self.last.load(Ordering::Relaxed) != self.number
    }

    fn tell(&self, told: Told) {
        let number = self.number;
        let last = Arc::clone(&self.last);
        // The window may be gone.
        let _ = self.window.queue(move |covers| {
            if last.load(Ordering::Relaxed) == number {
                covers.hear(told);
            }
        });
    }

    fn look_for(&self, title: &str) -> Result<(), Error> {
        let games = self.client.search(title)?;
        let place = meant(&games, title);
        let Some(game) = games.get(place).map(|game| game.id) else {
            self.tell(Told::Failed(Obstacle::NoGame));
            return Ok(());
        };
        self.tell(Told::Games(games, place));
        self.look_at(game)
    }

    fn look_at(&self, game: u64) -> Result<(), Error> {
        let covers = self.client.covers(game)?;
        if covers.is_empty() {
            self.tell(Told::Failed(Obstacle::NoCover));
            return Ok(());
        }
        self.tell(Told::Covers(covers.clone()));
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..FETCHERS {
                scope.spawn(|| {
                    while let Some((place, cover)) = {
                        let place = next.fetch_add(1, Ordering::Relaxed);
                        covers.get(place).map(|cover| (place, cover))
                    } {
                        if self.is_late() {
                            break;
                        }
                        // One that does not come leaves its place empty.
                        match self.fetch(&cover.preview, place.to_string()) {
                            Ok(path) => self.tell(Told::Preview(place, path)),
                            Err(error) => warn!(%error, "a small picture is missing"),
                        }
                    }
                });
            }
        });
        Ok(())
    }

    /// Writes a picture that the console accepts where the window can read it.
    fn fetch(&self, address: &str, name: String) -> anyhow::Result<PathBuf> {
        let picture = fit_cover(self.client.picture(address)?)?;
        let path = self.folder.join(name);
        fs::write(&path, picture)?;
        Ok(path)
    }
}

/// The place of the game that is named `title`, or else of the likeliest, which comes first.
fn meant(games: &[Game], title: &str) -> usize {
    let title = title.trim().to_lowercase();
    let named = games
        .iter()
        .position(|game| game.title.to_lowercase() == title);
    named.unwrap_or_default()
}

fn obstacle(error: &Error) -> Obstacle {
    match error {
        Error::Key => Obstacle::Key,
        Error::Busy => Obstacle::Busy,
        Error::Unreachable(_) => Obstacle::Unreachable,
        Error::Missing | Error::ElsewherePicture => Obstacle::NoPicture,
    }
}

told_to_window! { Covers:
    set_games(games: QStringList), games_changed;
    set_game(game: i32), game_changed;
    set_looking(looking: bool), looking_changed;
    set_taking(taking: bool), taking_changed;
    set_obstacle(obstacle: Obstacle), obstacle_changed;
}

impl Covers {
    pub fn look_for(mut self: Pin<&mut Self>, title: &QString) {
        self.as_mut().forget();
        let title = title.to_string();
        if title.trim().is_empty() {
            return;
        }
        self.as_mut().set_looking(true);
        self.list(move |request| request.look_for(&title));
    }

    pub fn choose_game(mut self: Pin<&mut Self>, place: i32) {
        let game = usize::try_from(place)
            .ok()
            .and_then(|it| self.found.get(it));
        let Some(game) = game.map(|game| game.id) else {
            return;
        };
        self.as_mut().show(Vec::new());
        self.as_mut().set_obstacle(Obstacle::None);
        self.as_mut().give_up_taking();
        self.as_mut().set_game(place);
        self.as_mut().set_looking(true);
        self.list(move |request| request.look_at(game));
    }

    /// Answers a request for covers, whose small pictures replace those of the last one.
    fn list(
        mut self: Pin<&mut Self>,
        answer: impl FnOnce(&Request) -> Result<(), Error> + Send + 'static,
    ) {
        let previews = new_folder();
        let folder = previews.as_ref().map(|folder| folder.path().to_owned());
        self.as_mut().rust_mut().previews = previews;
        let lists = Arc::clone(&self.lists);
        self.ask(lists, folder, answer);
    }

    fn give_up_taking(self: Pin<&mut Self>) {
        self.takes.fetch_add(1, Ordering::Relaxed);
        self.set_taking(false);
    }

    pub fn take(mut self: Pin<&mut Self>, row: i32) {
        let row = usize::try_from(row).ok();
        let row = row.and_then(|row| self.covers.get(row));
        let Some(row) = row.filter(|_| !self.taking) else {
            return;
        };
        let address = row.cover.picture.clone();
        let mut rust = self.as_mut().rust_mut();
        if rust.taken.is_none() {
            rust.taken = new_folder();
        }
        let taken = rust.taken.as_ref().map(|taken| taken.path().to_owned());
        let takes = Arc::clone(&self.takes);
        self.as_mut().set_obstacle(Obstacle::None);
        self.as_mut().set_taking(true);
        self.ask(takes, taken, move |request| {
            match request.fetch(&address, request.number.to_string()) {
                Ok(path) => request.tell(Told::Taken(path)),
                Err(error) => match error.downcast::<Error>() {
                    Ok(error) => return Err(error),
                    Err(error) => {
                        warn!(%error, "a cover cannot be used");
                        request.tell(Told::Failed(Obstacle::NoPicture));
                    }
                },
            }
            Ok(())
        });
    }

    /// Forgets what was found, and the answers that are still to come.
    pub fn forget(mut self: Pin<&mut Self>) {
        self.lists.fetch_add(1, Ordering::Relaxed);
        self.as_mut().show(Vec::new());
        self.as_mut().rust_mut().found.clear();
        self.as_mut().rust_mut().previews = None;
        self.as_mut().set_game(-1);
        self.as_mut().set_games(QStringList::default());
        self.as_mut().set_looking(false);
        self.as_mut().give_up_taking();
        self.set_obstacle(Obstacle::None);
    }

    /// Answers one request in a thread of its own, in the place of the one that is the last.
    fn ask(
        mut self: Pin<&mut Self>,
        last: Arc<AtomicU64>,
        folder: Option<PathBuf>,
        answer: impl FnOnce(&Request) -> Result<(), Error> + Send + 'static,
    ) {
        let key = home().map(|home| home.settings().cover_key);
        let client = Client::new(agent(USER_AGENT, DEADLINE), &key.unwrap_or_default());
        let Ok(client) = client else {
            return self.hear(Told::Failed(Obstacle::Key));
        };
        let Some(folder) = folder else {
            return self.hear(Told::Failed(Obstacle::NoPicture));
        };
        let request = Request {
            number: last.fetch_add(1, Ordering::Relaxed) + 1,
            last,
            window: self.qt_thread(),
            folder,
            client,
        };
        // Nothing waits for its end: it only asks, and the site can take long to answer.
        let asking = thread::Builder::new().name("covers".into()).spawn(move || {
            if let Err(error) = answer(&request) {
                warn!(%error, "no answer about covers");
                request.tell(Told::Failed(obstacle(&error)));
            }
        });
        if let Err(error) = asking {
            error!(%error, "no thread can start");
            self.as_mut().hear(Told::Failed(Obstacle::Unreachable));
        }
    }

    fn hear(mut self: Pin<&mut Self>, told: Told) {
        match told {
            Told::Games(games, place) => {
                let names = games.iter().map(|game| {
                    QString::from(&match game.year {
                        Some(year) => format!("{} ({year})", game.title),
                        None => game.title.clone(),
                    })
                });
                let names = QStringList::from(&names.collect::<QList<_>>());
                self.as_mut().rust_mut().found = games;
                self.as_mut().set_games(names);
                self.set_game(place as i32);
            }
            Told::Covers(covers) => {
                self.as_mut().set_looking(false);
                self.show(covers);
            }
            Told::Preview(place, path) => {
                if let Some(row) = self.as_mut().rust_mut().covers.get_mut(place) {
                    row.preview = Some(path);
                }
                let index = self.index(place as i32, 0, &QModelIndex::default());
                self.data_changed(&index, &index, &QList::default());
            }
            Told::Taken(path) => {
                self.as_mut().set_taking(false);
                self.taken(&url_of(&path));
            }
            Told::Failed(obstacle) => {
                self.as_mut().set_looking(false);
                self.as_mut().set_taking(false);
                self.set_obstacle(obstacle);
            }
        }
    }

    fn show(mut self: Pin<&mut Self>, covers: Vec<Cover>) {
        self.as_mut().begin_reset_model();
        let rows = covers.into_iter().map(|cover| Row {
            cover,
            preview: None,
        });
        self.as_mut().rust_mut().covers = rows.collect();
        self.as_mut().end_reset_model();
        self.count_changed();
    }

    pub fn count(&self) -> i32 {
        self.covers.len() as i32
    }

    pub fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() { 0 } else { self.count() }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let Some(row) = row.and_then(|row| self.covers.get(row)) else {
            return QVariant::default();
        };
        match role {
            PREVIEW => {
                let preview = row.preview.as_deref();
                QVariant::from(&preview.map(url_of).unwrap_or_default())
            }
            AUTHOR => {
                let author = row.cover.author.as_deref();
                QVariant::from(&QString::from(author.unwrap_or_default()))
            }
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        names.insert(PREVIEW, QByteArray::from("preview"));
        names.insert(AUTHOR, QByteArray::from("author"));
        names
    }
}

fn new_folder() -> Option<TempDir> {
    match tempfile::tempdir() {
        Ok(folder) => Some(folder),
        Err(error) => {
            error!(%error, "no picture can be kept");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_of_this_very_name_is_meant_or_the_first() {
        let games: Vec<_> = ["Quest II", "Quest", "QUEST"]
            .into_iter()
            .zip(1..)
            .map(|(title, id)| Game {
                id,
                title: title.to_owned(),
                year: None,
            })
            .collect();
        assert_eq!(meant(&games, " quest "), 1);
        assert_eq!(meant(&games, "Quest 2"), 0);
    }
}
