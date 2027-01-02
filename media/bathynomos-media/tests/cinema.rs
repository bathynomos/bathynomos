//! Watches what a Jellyfin has, beside the drives.

#[path = "../../bathynomos-kit/tests/server/mod.rs"]
mod server;

use std::error::Error;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_film_core::decoder::{self, Decoder};
use bathynomos_film_core::drive::{Contents, Written};
use bathynomos_media::Films;
use bathynomos_media::servers::{self, Account, Served, Servers};
use bathynomos_media::source::Source;
use bathynomos_media::title::{Id, Title};
use serde_json::{Value, json};

use server::{Answer, Request, serve};

type TestResult = Result<(), Box<dyn Error>>;

const SECOND: i64 = 10_000_000;

/// Has a film of 6000 seconds, and a series of three episodes of 1000 seconds.
#[derive(Clone, Default)]
struct Jellyfin(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    /// Where the viewer is in the film, in seconds.
    film: i64,
    /// How many episodes were watched.
    watched: u32,
    /// How many sessions began, and those that are over.
    sessions: u32,
    over: Vec<String>,
    is_away: bool,
    /// How many requests it did not answer.
    missed: u32,
    /// How many videos it was told of.
    begun: u32,
    /// The videos that the viewer has stopped here, and where.
    stopped: Vec<(String, i64)>,
}

impl Jellyfin {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(&self, request: &Request) -> Answer {
        let mut known = self.known();
        let film = json!({
            "PlaybackPositionTicks": known.film * SECOND, "LastPlayedDate": "2026-12-20T20:00:00Z"
        });
        let episode = |number: u32| {
            let is_watched = number <= known.watched;
            let date = is_watched.then(|| format!("2026-12-2{number}T20:00:00Z"));
            json!({
                "Id": format!("light-{number}"), "Name": format!("Part {number}"),
                "Type": "Episode", "SeriesId": "light", "ParentIndexNumber": 1,
                "IndexNumber": number, "RunTimeTicks": 1000 * SECOND,
                "UserData": { "Played": is_watched, "LastPlayedDate": date },
            })
        };
        let tide = json!({
            "Id": "tide", "Name": "Tide", "Type": "Movie", "ProductionYear": 2021,
            "RunTimeTicks": 6000 * SECOND, "UserData": film,
        });
        let items = match &*request.path {
            // As it says while it starts.
            _ if known.is_away => {
                known.missed += 1;
                return (503, Value::Null);
            }
            "/System/Info/Public" => {
                let server = json!({
                    "ProductName": "Jellyfin Server", "StartupWizardCompleted": true,
                    "Id": "x", "ServerName": "nas"
                });
                return (200, server);
            }
            "/Users/AuthenticateByName" => {
                let name = &request.body["Username"];
                let user = json!({ "Id": name, "Name": name });
                known.sessions += 1;
                let key = format!("key{}", known.sessions);
                return (200, json!({ "AccessToken": key, "User": user }));
            }
            "/Sessions/Logout" => {
                known.over.push(request.authorization.clone());
                return (204, Value::Null);
            }
            "/Users/Me" => return (200, json!({ "Name": "Ada" })),
            "/UserItems/tide/UserData" if request.body.is_null() => return (200, film),
            "/UserItems/tide/UserData" => {
                let at = request.body["PlaybackPositionTicks"].as_i64();
                known.film = at.unwrap_or_default() / SECOND;
                return (200, film);
            }
            path if path.starts_with("/UserItems/light") => return (200, json!({})),
            "/Sessions/Playing/Stopped" => {
                let id = request.body["ItemId"].as_str().unwrap_or_default();
                let at = request.body["PositionTicks"].as_i64().unwrap_or_default() / SECOND;
                if id == "tide" && request.body["Failed"] != json!(true) {
                    known.film = at;
                }
                known.stopped.push((id.to_owned(), at));
                return (204, Value::Null);
            }
            "/Sessions/Playing" => {
                known.begun += 1;
                return (204, Value::Null);
            }
            path if path.starts_with("/Sessions/") => return (204, Value::Null),
            "/UserItems/Resume" if known.film > 0 => json!([tide]),
            "/Shows/light/Episodes" => json!([episode(1), episode(2), episode(3)]),
            "/Items" if request.query.contains("includeItemTypes=Movie") => {
                json!([{ "Id": "light", "Name": "Lighthouse", "Type": "Series" }, tide])
            }
            "/UserItems/Resume" | "/Shows/NextUp" | "/Items" | "/LiveTv/Channels" => json!([]),
            _ => return (404, Value::Null),
        };
        (200, json!({ "Items": items }))
    }

    /// Signs in there.
    fn account(&self) -> Result<Account, Box<dyn Error>> {
        self.account_of("Ada")
    }

    fn account_of(&self, viewer: &str) -> Result<Account, Box<dyn Error>> {
        let here = self.clone();
        let address = serve(move |request| here.answer(request))?;
        let found = servers::find(&address).map_err(|it| format!("{it:?}"))?;
        let found = found.first().ok_or("there is no server")?;
        Ok(found
            .sign_in(viewer, "reef")
            .map_err(|it| format!("{it:?}"))?)
    }

    fn wait_for(&self, is_there: impl Fn(&Known) -> bool) -> MutexGuard<'_, Known> {
        let since = Instant::now();
        while !is_there(&self.known()) && since.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(10));
        }
        self.known()
    }

    fn wait_for_stops(&self, count: usize) -> Vec<(String, i64)> {
        self.wait_for(|it| it.stopped.len() >= count)
            .stopped
            .clone()
    }
}

/// Every film lasts a hundred minutes.
struct Films100;

impl Decoder for Films100 {
    fn contents(&self, _: &Path) -> io::Result<Contents> {
        Ok(Contents::Video(Written {
            length: Some(6000.0),
            ..Written::default()
        }))
    }

    fn cover(&self, _: &Path) -> Result<Vec<u8>, decoder::Error> {
        Err("there is none".into())
    }

    fn frame(&self, _: &Path, _: u32) -> Result<Vec<u8>, decoder::Error> {
        Err("there is none".into())
    }
}

fn films(roots: Vec<PathBuf>, state: &Path) -> io::Result<Films> {
    let films = Films::new(Arc::new(Films100), state, None, None)?;
    films.show(&roots);
    Ok(films)
}

fn names(titles: &[Title]) -> Vec<&str> {
    titles.iter().map(|it| &*it.name).collect()
}

#[test]
fn a_film_of_a_server_goes_on_from_where_it_was_left_last() -> TestResult {
    let directory = tempfile::tempdir()?;
    let server = Jellyfin::default();
    server.known().film = 600;
    let account = server.account()?;
    let films = films(Vec::new(), directory.path())?;
    films.link(&account)?;
    assert!(films.collection().held.is_empty());
    assert_eq!(films.ask(&account), Ok(true));
    assert_eq!(films.ask(&account), Ok(false));
    let all = films.collection();
    assert_eq!(names(&all.held), ["Lighthouse", "Tide"]);
    assert_eq!(names(&all.started), ["Tide"]);
    assert_eq!(all.started[0].reached.map(|it| it.share), Some(0.1));

    // Another device went on.
    server.known().film = 1200;
    let mut video = films.video(&all.held[1]).ok_or("it is gone")?;
    assert_eq!(video.start, 1200.0);
    video.follower.keep(3000.0);
    drop(video);
    // Before the server tells it.
    let started = films.collection().started;
    assert_eq!(started[0].reached.map(|it| it.share), Some(0.5));
    assert_eq!(server.wait_for_stops(1), [("tide".to_owned(), 3000)]);

    // One that never showed anything stays where it was.
    server.known().film = 3000;
    drop(films.video(&all.held[1]));
    server.wait_for_stops(2);
    let started = films.collection().started;
    assert_eq!(started[0].reached.map(|it| it.share), Some(0.5));

    films.unlink(&account)?;
    assert!(films.collection().held.is_empty());
    assert!(films.video(&all.held[1]).is_none());
    Ok(())
}

#[test]
fn a_series_of_a_server_goes_on_with_the_episode_that_follows() -> TestResult {
    let directory = tempfile::tempdir()?;
    let server = Jellyfin::default();
    let account = server.account()?;
    let films = films(Vec::new(), directory.path())?;
    films.link(&account)?;
    films.ask(&account).map_err(|it| format!("{it:?}"))?;
    let all = films.collection();
    let series = &all.held[0];
    assert!(matches!(series.id, Id::Series(_)) && all.started.is_empty());
    let told = films.told(&series.id).ok_or("it is gone")?;
    assert_eq!(told.sections.len(), 1);
    assert_eq!(told.sections[0].entries.len(), 3);
    assert!(!told.is_under_way);

    // The first one was watched elsewhere since.
    server.known().watched = 1;
    let mut video = films.video(series).ok_or("it is gone")?;
    assert_eq!(video.title.name, "Part 2");
    assert_eq!(video.next.as_ref().map(|it| &*it.name), Some("Part 3"));
    video.follower.finish(1000.0);
    drop(video);
    assert_eq!(names(&films.collection().started), ["Part 3"]);
    assert_eq!(server.wait_for_stops(1), [("light-2".to_owned(), 1000)]);
    Ok(())
}

#[test]
fn a_film_that_is_on_a_drive_too_is_there_once_and_read_from_it() -> TestResult {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("drive");
    fs::create_dir(&root)?;
    let file = root.join("Tide (2021).mkv");
    let aside = directory.path().join("aside.mkv");
    File::create(&file)?.set_len(1 << 20)?;
    let server = Jellyfin::default();
    let account = server.account()?;
    let films = films(vec![root], &directory.path().join("state"))?;
    assert!(films.read_inside());
    films.link(&account)?;
    films.ask(&account).map_err(|it| format!("{it:?}"))?;
    let all = films.collection();
    assert_eq!(names(&all.held), ["Lighthouse", "Tide"]);

    let mut video = films.video(&all.held[1]).ok_or("it is gone")?;
    assert_eq!(video.reel().open()?.metadata()?.len(), 1 << 20);
    video.follower.keep(3000.0);
    drop(video);
    // The server knows it all the same.
    assert_eq!(server.wait_for_stops(1), [("tide".to_owned(), 3000)]);

    // The drive is unplugged as the film starts.
    let video = films.video(&all.held[1]).ok_or("it is gone")?;
    fs::rename(&file, &aside)?;
    assert_ne!(video.reel().open()?.metadata()?.len(), 1 << 20);
    drop(video);
    fs::rename(&aside, &file)?;
    // All that came before was told.
    assert_eq!(server.wait_for(|it| it.begun == 2).begun, 2);

    // A server that does not answer is asked no more for what the drive has.
    server.known().is_away = true;
    drop(films.video(&all.held[1]).ok_or("it is gone")?);
    let mut asleep = server.known();
    let since = Instant::now();
    drop(films.video(&all.held[1]).ok_or("it is gone")?);
    assert!(since.elapsed() < Duration::from_secs(1));
    asleep.is_away = false;
    drop(asleep);

    // Another device marked it as not watched: the drive does not bring the place back.
    server.known().film = 0;
    films.ask(&account).map_err(|it| format!("{it:?}"))?;
    assert!(films.collection().started.is_empty());
    assert_eq!(films.video(&all.held[1]).ok_or("it is gone")?.start, 0.0);

    // The drive keeps what it has, and where the viewer is.
    films.unlink(&account)?;
    // So does a film that another server has too.
    let account = Jellyfin::default().account_of("Tom")?;
    films.link(&account)?;
    films.ask(&account).map_err(|it| format!("{it:?}"))?;
    let tide = films.collection().held[1].clone();
    assert_eq!(films.video(&tide).ok_or("it is gone")?.start, 3000.0);
    films.unlink(&account)?;
    let all = films.collection();
    assert_eq!(names(&all.held), ["Tide"]);
    assert_eq!(all.started[0].reached.map(|it| it.share), Some(0.5));
    Ok(())
}

#[test]
fn a_session_that_another_one_replaces_is_over() -> TestResult {
    let directory = tempfile::tempdir()?;
    let server = Jellyfin::default();
    let (first, second) = (server.account()?, server.account()?);
    let servers = Servers::open(directory.path().join("linked.json"), Vec::new());
    servers.link(&first)?;
    servers.link(&first)?;
    servers.link(&second)?;
    let known = server.wait_for(|it| !it.over.is_empty());
    assert_eq!(known.over.len(), 1);
    assert!(known.over[0].contains(r#"Token="key1""#));
    Ok(())
}

#[test]
fn a_place_left_while_the_server_was_away_is_not_lost() -> TestResult {
    let directory = tempfile::tempdir()?;
    let server = Jellyfin::default();
    server.known().film = 600;
    let account = server.account()?;
    let films = films(Vec::new(), directory.path())?;
    films.link(&account)?;
    films.ask(&account).map_err(|it| format!("{it:?}"))?;
    let come_back = |film| {
        let mut known = server.wait_for(|it| it.missed > 0);
        assert!(known.missed > 0);
        (known.is_away, known.missed, known.film) = (false, 0, film);
    };
    let tide = films.collection().held[1].clone();

    let mut video = films.video(&tide).ok_or("it is gone")?;
    server.known().is_away = true;
    video.follower.keep(3000.0);
    drop(video);
    come_back(600);
    let mut video = films.video(&tide).ok_or("it is gone")?;
    assert_eq!(video.start, 3000.0);
    assert_eq!(server.wait_for(|it| it.film == 3000).film, 3000);
    video.follower.keep(3100.0);
    drop(video);
    let stopped = server.wait_for(|it| it.stopped.iter().any(|(_, at)| *at == 3100));
    assert!(stopped.stopped.iter().any(|(_, at)| *at == 3100));
    drop(stopped);

    // Another device went further meanwhile: the viewer goes on from there, and the server
    // hears of it again.
    server.known().film = 3100;
    let mut video = films.video(&tide).ok_or("it is gone")?;
    server.known().is_away = true;
    video.follower.keep(3200.0);
    drop(video);
    come_back(4000);
    let mut video = films.video(&tide).ok_or("it is gone")?;
    assert_eq!(video.start, 4000.0);
    video.follower.keep(4200.0);
    drop(video);
    let known = server.wait_for(|it| it.stopped.iter().any(|(_, at)| *at == 4200));
    assert!(known.stopped.iter().any(|(_, at)| *at == 4200));
    Ok(())
}

/// Its drive is unplugged as it opens a film.
#[derive(Default)]
struct Unplugged(OnceLock<Weak<Films>>);

impl Decoder for Unplugged {
    fn contents(&self, file: &Path) -> io::Result<Contents> {
        if let Some(films) = self.0.get().and_then(Weak::upgrade) {
            films.show(&[]);
        }
        Films100.contents(file)
    }

    fn cover(&self, file: &Path) -> Result<Vec<u8>, decoder::Error> {
        Films100.cover(file)
    }

    fn frame(&self, file: &Path, place: u32) -> Result<Vec<u8>, decoder::Error> {
        Films100.frame(file, place)
    }
}

#[test]
fn a_drive_that_goes_while_it_is_read_takes_its_films() -> TestResult {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("drive");
    fs::create_dir(&root)?;
    for name in ["Reef (2019).mkv", "Tide (2021).mkv"] {
        File::create(root.join(name))?.set_len(1 << 20)?;
    }
    let decoder = Arc::new(Unplugged::default());
    let films = Films::new(
        Arc::clone(&decoder) as _,
        &directory.path().join("state"),
        None,
        None,
    )?;
    let films = Arc::new(films);
    films.show(std::slice::from_ref(&root));
    assert_eq!(films.collection().held.len(), 2);
    let _ = decoder.0.set(Arc::downgrade(&films));
    // The second one is not opened.
    assert!(films.read_inside());
    assert!(films.collection().held.is_empty());
    assert!(!films.read_inside());

    films.show(&[root]);
    assert_eq!(names(&films.collection().held), ["Reef", "Tide"]);
    Ok(())
}
