//! What a Freebox tells at home of its channels: their list, their logos and
//! what they show. Free documents how to find the version of its interface, but
//! not the part about television: the channels have to do without what is
//! missing.

use std::collections::HashMap;

use bathynomos_kit::http;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use ureq::Agent;

use crate::tv::Programme;

/// Where every Freebox is, from home.
pub const ADDRESS: &str = "http://mafreebox.freebox.fr";
/// The list of its channels, in the M3U format.
pub const CHANNELS: &str = "/freeboxtv/playlist.m3u";
/// The programmes are given for this many hours at once.
const HOURS: i64 = 2;

pub struct Freebox {
    agent: Agent,
    address: String,
    /// The path of the version of its interface.
    interface: String,
}

/// What is known of a channel beside its place in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The [`Programme::channel`] of what it shows.
    pub id: String,
    /// The path of its logo.
    pub logo: Option<String>,
}

#[derive(Deserialize)]
struct Version {
    api_version: String,
    api_base_url: String,
}

#[derive(Deserialize)]
struct Answer<T> {
    result: Option<T>,
}

#[derive(Deserialize)]
struct Bouquet {
    id: u32,
}

#[derive(Deserialize)]
struct Placed {
    uuid: String,
    number: u32,
    #[serde(default)]
    sub_number: u32,
}

#[derive(Deserialize)]
struct Described {
    logo_url: Option<String>,
}

#[derive(Deserialize)]
struct Shown {
    id: String,
    /// In seconds, as is the duration.
    date: i64,
    duration: i64,
    title: String,
    #[serde(default)]
    sub_title: String,
    #[serde(default)]
    desc: String,
    picture: Option<String>,
}

impl Freebox {
    /// The one at this address, if there is one.
    pub fn find(address: &str) -> http::Result<Self> {
        let agent = http::agent();
        let answer = agent.get(format!("{address}/api_version")).call()?;
        let Version {
            api_version,
            api_base_url,
        } = http::read(answer)?;
        let major = api_version.split('.').next().unwrap_or_default();
        Ok(Self {
            agent,
            address: address.to_owned(),
            interface: format!("{api_base_url}v{major}/tv"),
        })
    }

    /// The list of its channels, for [`crate::channel_list::read`].
    pub fn list(&self) -> http::Result<String> {
        let list = self.fetch(CHANNELS)?;
        Ok(String::from_utf8_lossy(&list).into_owned())
    }

    /// What is known of its channels, by their numbers in the list.
    pub fn about(&self) -> http::Result<HashMap<String, About>> {
        let bouquets: Vec<Bouquet> = self.ask("bouquets")?;
        let first = bouquets.first().ok_or(http::Error::Missing)?;
        let placed: Vec<Placed> = self.ask(&format!("bouquets/{}/channels", first.id))?;
        let mut described: HashMap<String, Described> = self.ask("channels")?;
        let about = placed.into_iter().map(|it| {
            let number = match it.sub_number {
                0 => it.number.to_string(),
                sub => format!("{}.{sub}", it.number),
            };
            let logo = described.remove(&it.uuid).and_then(|it| it.logo_url);
            (number, About { id: it.uuid, logo })
        });
        Ok(about.collect())
    }

    /// What every channel shows at this time and until two hours later at most, in no
    /// order. It refuses who asks for many at once.
    pub fn programmes(&self, at: Timestamp) -> http::Result<Vec<Programme>> {
        let length = HOURS * 3600;
        let start = at.as_second().div_euclid(length) * length;
        let shown: HashMap<String, HashMap<String, Shown>> =
            self.ask(&format!("epg/by_time/{start}"))?;
        let programmes = shown.into_iter().flat_map(|(channel, shown)| {
            shown
                .into_values()
                .filter_map(move |it| it.programme(&channel))
        });
        Ok(programmes.collect())
    }

    /// A logo or the picture of a programme, by its path.
    pub fn picture(&self, path: &str) -> http::Result<Vec<u8>> {
        // What comes before would be part of the name of another host.
        if !path.starts_with('/') {
            return Err(http::Error::Missing);
        }
        self.fetch(path)
    }

    fn fetch(&self, path: &str) -> http::Result<Vec<u8>> {
        let answer = self.agent.get(format!("{}{path}", self.address)).call()?;
        http::read_whole(answer)
    }

    fn ask<T: DeserializeOwned>(&self, what: &str) -> http::Result<T> {
        let address = format!("{}{}/{what}", self.address, self.interface);
        let answer: Answer<T> = http::read(self.agent.get(address).call()?)?;
        answer.result.ok_or(http::Error::Missing)
    }
}

impl Shown {
    fn programme(self, channel: &str) -> Option<Programme> {
        let start = Timestamp::from_second(self.date).ok()?;
        let end = start
            .checked_add(SignedDuration::from_secs(self.duration))
            .ok()
            .filter(|end| *end > start)?;
        Some(Programme {
            id: self.id,
            channel: channel.to_owned(),
            name: self.title,
            episode: Some(self.sub_title).filter(|it| !it.is_empty()),
            synopsis: self.desc,
            start,
            end,
            picture: self.picture,
        })
    }
}
