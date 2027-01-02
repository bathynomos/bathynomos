//! bathynomos-steamgriddb: finds covers on SteamGridDB for the console, which starts it for
//! one task (`protocols/cover-source.md`).

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use anyhow::Context as _;
use bathynomos_cover_source::{Answer, Cover, End, Game, Request, Task};
use bathynomos_steamgriddb::{Client, Error, agent};

/// How long one answer of the site may take.
const DEADLINE: Duration = Duration::from_secs(30);

/// The small pictures that are brought at once.
const AT_ONCE: usize = 4;

/// The name of the whole picture in the directory.
const PICTURE: &str = "picture";

fn main() -> anyhow::Result<()> {
    let request: Request =
        serde_json::from_reader(io::stdin().lock()).context("cannot read the request")?;
    let end = match serve(&request, tell) {
        Ok(()) => End::Done,
        Err(Stop::Site(error)) => {
            eprintln!("{error}");
            End::from(&error)
        }
        Err(Stop::Console(error)) => return Err(error.into()),
    };
    tell(&Answer::End(end))?;
    Ok(())
}

/// Why a task ends early.
enum Stop {
    Site(Error),
    /// The console does not listen, or its directory cannot be written.
    Console(io::Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Site(error)
    }
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Console(error)
    }
}

fn tell(answer: &Answer) -> io::Result<()> {
    let mut line = serde_json::to_vec(answer)?;
    line.push(b'\n');
    let mut output = io::stdout().lock();
    output.write_all(&line)?;
    output.flush()
}

fn serve(request: &Request, tell: impl Fn(&Answer) -> io::Result<()>) -> Result<(), Stop> {
    let key = request.key.as_deref().unwrap_or_default();
    let client = Client::new(agent("BathynomOS", DEADLINE), key)?;
    match &request.task {
        Task::Search { title } => {
            for game in client.search(title)? {
                tell(&Answer::Game(Game {
                    id: game.id.to_string(),
                    title: game.title,
                    year: game.year,
                }))?;
            }
        }
        Task::List { game } => {
            // Any other id is of no game.
            let covers = match game.parse() {
                Ok(game) => client.covers(game)?,
                Err(_) => Vec::new(),
            };
            for cover in &covers {
                tell(&Answer::Cover(Cover {
                    id: cover.picture.clone(),
                    author: cover.author.clone(),
                }))?;
            }
            bring_previews(&client, &covers, &request.directory, tell)?;
        }
        Task::Fetch { cover } => {
            let picture = client.picture(cover)?;
            write(&request.directory, PICTURE, &picture)?;
            tell(&Answer::Picture {
                file: PICTURE.to_owned(),
            })?;
        }
    }
    Ok(())
}

/// Brings the small pictures, the first ones first. One that does not come leaves the others.
fn bring_previews(
    client: &Client,
    covers: &[bathynomos_steamgriddb::Cover],
    directory: &Path,
    tell: impl Fn(&Answer) -> io::Result<()>,
) -> Result<(), Stop> {
    let next = AtomicUsize::new(0);
    let (brought, arrivals) = mpsc::channel();
    thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            let brought = brought.clone();
            let next = &next;
            scope.spawn(move || {
                loop {
                    let place = next.fetch_add(1, Ordering::Relaxed);
                    let Some(cover) = covers.get(place) else {
                        return;
                    };
                    let picture = client.picture(&cover.preview);
                    if brought.send((place, cover, picture)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(brought);
        for (place, cover, picture) in arrivals {
            let picture = match picture {
                Ok(picture) => picture,
                Err(error) => {
                    eprintln!("a small picture is missing: {error}");
                    continue;
                }
            };
            let file = place.to_string();
            write(directory, &file, &picture)?;
            tell(&Answer::Preview {
                cover: cover.picture.clone(),
                file,
            })?;
        }
        Ok(())
    })
}

/// Writes a file whole or not at all.
fn write(directory: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let partial = directory.join(format!("{name}.partial"));
    fs::write(&partial, bytes)?;
    fs::rename(partial, directory.join(name))
}
