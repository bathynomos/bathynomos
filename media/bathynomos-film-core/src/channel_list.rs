//! Reads a list of channels in the M3U format, as a box, a tuner or a server at
//! home gives it.

use std::collections::HashMap;

use crate::tv::Channel;

/// What comes before the service of a channel, in the lists of a Freebox.
const FREEBOX: &str = "/fbxtv_pub/stream?";

/// A channel of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub channel: Channel,
    /// The address of its logo.
    pub logo: Option<String>,
    /// Where it is received, in each of its qualities: the first one is the
    /// choice of the list, and the others stand in for it.
    pub locations: Vec<String>,
}

/// What is told of a channel, on the line before its address.
#[derive(Default)]
struct Entry<'a> {
    number: Option<&'a str>,
    name: &'a str,
    logo: Option<&'a str>,
}

/// The channels in the order of the list; none when it is not a list of channels.
pub fn read(list: &str) -> Vec<Listed> {
    let mut channels: Vec<Listed> = Vec::new();
    let mut places = HashMap::new();
    let mut told = None;
    for line in list.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(entry) = line.strip_prefix("#EXTINF:") {
            told = Some(Entry::read(entry));
        } else if !line.is_empty() && !line.starts_with('#') {
            let Some(entry) = told.take().filter(|_| is_received(line)) else {
                continue;
            };
            let entry = entry.at(line);
            if entry.name.is_empty() {
                continue;
            }
            let place = *places.entry((entry.number, entry.name)).or_insert_with(|| {
                channels.push(entry.listed());
                channels.len() - 1
            });
            channels[place].locations.push(line.to_owned());
        }
    }
    channels
}

fn is_received(address: &str) -> bool {
    address.split_once("://").is_some_and(|(scheme, _)| {
        ["http", "https", "rtsp"]
            .iter()
            .any(|it| scheme.eq_ignore_ascii_case(it))
    })
}

impl<'a> Entry<'a> {
    /// A length, attributes such as `tvg-logo="…"`, then a comma and the name.
    fn read(entry: &'a str) -> Self {
        let mut this = Self::default();
        let mut rest = entry;
        while let Some(end) = rest.find([',', '"']) {
            let (before, after) = (&rest[..end], &rest[end + 1..]);
            if rest[end..].starts_with(',') {
                this.name = after.trim();
                break;
            }
            let Some((value, after)) = after.split_once('"') else {
                break;
            };
            let key = before.trim_end_matches('=').split_whitespace().last();
            let value = Some(value.trim()).filter(|it| !it.is_empty());
            match key {
                Some("tvg-chno" | "channel-number") => this.number = value,
                Some("tvg-logo") => this.logo = value,
                _ => {}
            }
            rest = after;
        }
        this
    }

    /// The same, once it is known who wrote it.
    fn at(mut self, address: &str) -> Self {
        // `2 - France 2 (HD)`: the number and the quality are in the name.
        if address.contains(FREEBOX)
            && let Some((number, name)) = self.name.split_once(" - ")
        {
            self.number = Some(number);
            self.name = name.rsplit_once(" (").map_or(name, |(name, _)| name);
        }
        self
    }

    fn listed(&self) -> Listed {
        let number = self.number.map(str::to_owned);
        Listed {
            channel: Channel {
                id: format!("{} {}", self.number.unwrap_or_default(), self.name),
                number,
                name: self.name.to_owned(),
                logo: None,
            },
            logo: self.logo.map(str::to_owned),
            locations: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(list: &str) -> Vec<(Option<String>, String, usize)> {
        let channels = read(list).into_iter();
        channels
            .map(|it| (it.channel.number, it.channel.name, it.locations.len()))
            .collect()
    }

    #[test]
    fn the_qualities_of_a_channel_are_one_channel() {
        let list = "#EXTM3U
#EXTINF:0,2 - Mer (auto)
rtsp://box.example/fbxtv_pub/stream?namespace=1&service=201
#EXTINF:0,2 - Mer (HD)
rtsp://box.example/fbxtv_pub/stream?namespace=1&service=201&flavour=hd
#EXTINF:0,31 - Mer - Nord (Ouest) (bas débit)
rtsp://box.example/fbxtv_pub/stream?namespace=1&service=310&flavour=ld
#EXTINF:0,40 - Mer (standard)
rtsp://box.example/fbxtv_pub/stream?namespace=1&service=400&flavour=sd
";
        let number = |it: &str| Some(it.to_owned());
        assert_eq!(
            told(list),
            [
                (number("2"), "Mer".to_owned(), 2),
                (number("31"), "Mer - Nord (Ouest)".to_owned(), 1),
                (number("40"), "Mer".to_owned(), 1),
            ]
        );
        assert!(!read(list)[0].locations[0].contains("flavour"));
    }

    #[test]
    fn the_attributes_of_a_list_are_read() {
        let list = "\u{feff}#EXTM3U url-tvg=\"http://tuner.example/guide\"\r
#EXTINF:-1 tvg-chno=\"4.1\" tvg-logo=\"http://tuner.example/4.png\" group-title=\"News, local\",River, live (HD)\r
#EXTVLCOPT:network-caching=1000\r
http://tuner.example:5004/auto/v4.1\r
#EXTINF:-1,Hills\r
HTTPS://tuner.example/hills\r
";
        let channels = read(list);
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].channel.number.as_deref(), Some("4.1"));
        assert_eq!(channels[0].channel.name, "River, live (HD)");
        assert_eq!(
            channels[0].logo.as_deref(),
            Some("http://tuner.example/4.png")
        );
        assert_eq!(channels[1].channel.name, "Hills");
        assert_eq!(channels[1].channel.number, None);
    }

    #[test]
    fn what_is_not_a_channel_is_left_out() {
        for list in [
            "",
            "<html>\nhttp://box.example\n</html>",
            "#EXTM3U\n#EXTINF:10,\nhttp://box.example/piece.ts",
            "#EXTM3U\n#EXTINF:0,Secret\nfile:///etc/passwd",
            "#EXTM3U\n#EXTINF:0,River\nriver.ts",
            "#EXTM3U\n#EXTINF:0 tvg-logo=\"cut",
        ] {
            assert_eq!(read(list), [], "{list}");
        }
    }
}
