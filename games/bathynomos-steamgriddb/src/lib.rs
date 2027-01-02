//! The covers of [SteamGridDB](https://www.steamgriddb.com), a site where players share
//! them. Each player asks with a key of their own, for one game at a time.
//!
//! [`Client`] is for the preparation tool. The program beside it answers the console
//! (`protocols/cover-source.md`), which installs it from a recipe.

use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use ureq::http::{Response, StatusCode, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};

const SERVICE: &str = "https://www.steamgriddb.com/api/v2";

/// Most bytes of a list.
const LIST_LIMIT: u64 = 4 << 20;
/// Most bytes of a picture: what the console accepts for a cover.
const PICTURE_LIMIT: u64 = 8 << 20;

/// What the site gives in one answer at most.
const MOST_COVERS: usize = 50;

/// The sizes of its covers by shape, the best for a square tile first.
const SHAPES: [&str; 3] = [
    "1024x1024,512x512",
    "600x900,660x930,342x482",
    "920x430,460x215",
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("SteamGridDB does not accept this key")]
    Key,
    /// It asks to be left alone for a while, or has a failure of its own.
    #[error("SteamGridDB is busy")]
    Busy,
    #[error("SteamGridDB cannot be reached: {0}")]
    Unreachable(#[source] ureq::Error),
    #[error("SteamGridDB has nothing there any more")]
    Missing,
    #[error("the address of this picture is not one of SteamGridDB")]
    ElsewherePicture,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<ureq::Error> for Error {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(401) => Self::Key,
            ureq::Error::StatusCode(404 | 410) => Self::Missing,
            ureq::Error::StatusCode(403 | 408 | 429 | 500..) => Self::Busy,
            error => Self::Unreachable(error),
        }
    }
}

/// A game that the site knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub id: u64,
    pub title: String,
    /// The year it came out, when the site tells it.
    pub year: Option<u16>,
}

/// A cover of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover {
    /// The address of the whole picture.
    pub picture: String,
    /// The address of a small one.
    pub preview: String,
    pub author: Option<String>,
}

/// Talks to the site with the key of a player. Each call waits for the answer, for as long
/// as the agent allows.
pub struct Client {
    agent: Agent,
    service: String,
    key: String,
}

impl Client {
    /// Fails for what cannot be a key.
    pub fn new(agent: Agent, key: &str) -> Result<Self> {
        Self::at(SERVICE, agent, key)
    }

    fn at(service: &str, agent: Agent, key: &str) -> Result<Self> {
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Error::Key);
        }
        Ok(Self {
            agent,
            service: service.to_owned(),
            key: key.to_owned(),
        })
    }

    /// The games whose name is like `title`, the likeliest first.
    pub fn search(&self, title: &str) -> Result<Vec<Game>> {
        #[derive(Deserialize)]
        struct Found {
            id: u64,
            name: String,
            /// In seconds since 1 January 1970.
            release_date: Option<i64>,
        }
        let title = title.trim();
        if title.is_empty() {
            return Ok(Vec::new());
        }
        let path = format!("search/autocomplete/{}", encoded(title));
        let found: Vec<Found> = self.list(&path)?;
        let games = found.into_iter().map(|game| Game {
            id: game.id,
            title: game.name,
            year: game.release_date.and_then(year_of),
        });
        Ok(games.collect())
    }

    /// The covers of a game: the square ones, then the upright ones, then the wide ones.
    /// Only still PNG and JPEG pictures, without those for adults and the jokes.
    pub fn covers(&self, game: u64) -> Result<Vec<Cover>> {
        #[derive(Deserialize)]
        struct Found {
            url: String,
            thumb: String,
            author: Option<Author>,
        }
        #[derive(Deserialize)]
        struct Author {
            name: Option<String>,
        }
        let mut covers = Vec::new();
        for shape in SHAPES {
            let path = format!(
                "grids/game/{game}?dimensions={shape}&mimes=image/png,image/jpeg\
                 &types=static&nsfw=false&humor=false"
            );
            let found: Vec<Found> = self.list(&path)?;
            covers.extend(found.into_iter().map(|cover| Cover {
                picture: cover.url,
                preview: cover.thumb,
                author: cover.author.and_then(|author| author.name),
            }));
            if covers.len() >= MOST_COVERS {
                covers.truncate(MOST_COVERS);
                break;
            }
        }
        Ok(covers)
    }

    /// The bytes of a picture, by one of the addresses of a [`Cover`]. They are not checked.
    pub fn picture(&self, address: &str) -> Result<Vec<u8>> {
        if !self.is_of_the_site(address) {
            return Err(Error::ElsewherePicture);
        }
        // Without the key: whoever serves the pictures has no use for it.
        let request = self.agent.get(address).config().max_redirects(0).build();
        let answer = request.call()?;
        if answer.status() != StatusCode::OK {
            return Err(Error::Missing);
        }
        read(answer, PICTURE_LIMIT)
    }

    /// Whether the site serves pictures there. An answer could otherwise have its reader ask
    /// any machine of the player's network.
    fn is_of_the_site(&self, address: &str) -> bool {
        let Ok(address) = address.parse::<Uri>() else {
            return false;
        };
        let Ok(service) = self.service.parse::<Uri>() else {
            return false;
        };
        let (Some(host), Some(service_host)) = (address.host(), service.host()) else {
            return false;
        };
        let site = service_host.strip_prefix("www.").unwrap_or(service_host);
        let below = host.strip_suffix(site);
        address.scheme() == service.scheme()
            && below.is_some_and(|below| below.is_empty() || below.ends_with('.'))
    }

    /// What the service has in a list; nothing for what it does not know.
    fn list<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        #[derive(Deserialize)]
        struct Answer<T> {
            data: Vec<T>,
        }
        let answer = self
            .agent
            .get(format!("{}/{path}", self.service))
            .header("Authorization", format!("Bearer {}", self.key))
            .config()
            .max_redirects(0)
            .build()
            .call();
        let answer = match answer.map_err(Error::from) {
            Err(Error::Missing) => return Ok(Vec::new()),
            answer => answer?,
        };
        let answer: Answer<T> = serde_json::from_slice(&read(answer, LIST_LIMIT)?)
            .map_err(|error| Error::Unreachable(ureq::Error::Json(error)))?;
        Ok(answer.data)
    }
}

fn read(mut answer: Response<Body>, limit: u64) -> Result<Vec<u8>> {
    let body = answer.body_mut().with_config().limit(limit);
    Ok(body.read_to_vec()?)
}

/// An agent that gives up after `deadline`, and trusts whom the system does.
pub fn agent(user_agent: &str, deadline: Duration) -> Agent {
    Agent::config_builder()
        .user_agent(user_agent)
        .timeout_global(Some(deadline))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// `text` as one segment of a path.
fn encoded(text: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            // Writing to a string does not fail.
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// The year of a date in seconds since 1 January 1970.
fn year_of(date: i64) -> Option<u16> {
    const DAY: i64 = 24 * 60 * 60;
    // Counted from 1 March of the year 0, for the leap day to end its year.
    let days = date.div_euclid(DAY) + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    let is_past_december = day_of_year >= 306;
    u16::try_from(era * 400 + year + i64::from(is_past_december)).ok()
}

impl From<&Error> for bathynomos_cover_source::End {
    fn from(error: &Error) -> Self {
        match error {
            Error::Key => Self::Key,
            Error::Busy => Self::Busy,
            Error::Missing => Self::Done,
            Error::Unreachable(_) | Error::ElsewherePicture => Self::Unreachable,
        }
    }
}

#[cfg(test)]
mod tests;
