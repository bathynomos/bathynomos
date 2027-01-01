//! Takes what tells of a person or of one console out of the logs
//! ([ADR 0111](../../../docs/adr/0111-the-logs-by-a-phone.md)).
//!
//! What is taken out leaves a placeholder, the same one everywhere, so that a reader can
//! follow one network or one file without knowing it. In doubt, a text is taken out: a name
//! that a program quotes looks like any other quoted word.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use regex::{Captures, Regex};

/// A shorter name would be found in what is not it.
const SHORTEST_NAME: usize = 3;

/// The directories at the root whose files are those of the system, the same on every
/// console. The kernel leaves `/sys` out of the paths of its devices, and `org` begins
/// those of the objects on the bus.
const SYSTEM_DIRECTORIES: [&str; 15] = [
    "bin", "boot", "dev", "devices", "efi", "etc", "lib", "lib64", "org", "proc", "run", "sbin",
    "sys", "usr", "var",
];

/// Those below them that hold what the player brought, or are named after it.
const PLAYER_DIRECTORIES: [&str; 5] = [
    "/dev/disk/by-",
    "/run/bathynomos/drives",
    "/run/media",
    "/usr/share/zoneinfo",
    "/var/lib/bathynomos",
];

/// The states and the settings that programs quote. A quoted text made of anything else may
/// be a name.
const PLAIN_WORDS: [&str; 62] = [
    "0",
    "1",
    "2",
    "CCMP",
    "FT-EAP",
    "FT-PSK",
    "FT-SAE",
    "GCMP-256",
    "NONE",
    "OPEN",
    "RSN",
    "SAE",
    "TKIP",
    "WPA",
    "WPA-EAP",
    "WPA-EAP-SHA256",
    "WPA-NONE",
    "WPA-PSK",
    "WPA-PSK-SHA256",
    "WPA2",
    "activated",
    "activating",
    "assume",
    "auth_alg",
    "auto",
    "carrier-changed",
    "config",
    "deactivating",
    "dependency-failed",
    "device-removed",
    "disconnected",
    "eth0",
    "external",
    "failed",
    "false",
    "full",
    "ieee80211w",
    "ip-check",
    "ip-config",
    "key_mgmt",
    "managed",
    "need-auth",
    "new-activation",
    "no",
    "no-secrets",
    "none",
    "now-managed",
    "prepare",
    "psk",
    "removed",
    "scan_ssid",
    "ssid",
    "ssid-not-found",
    "supplicant-disconnect",
    "supplicant-failed",
    "supplicant-timeout",
    "true",
    "unavailable",
    "unmanaged",
    "user-requested",
    "wlan0",
    "yes",
];

/// The kinds of what is taken out, as the placeholders name them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Name,
    Path,
    Server,
    Email,
    Secret,
    Serial,
    HardwareAddress,
    IpAddress,
    Id,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Path => "path",
            Self::Server => "server",
            Self::Email => "email",
            Self::Secret => "secret",
            Self::Serial => "serial",
            Self::HardwareAddress => "hardware-address",
            Self::IpAddress => "ip-address",
            Self::Id => "id",
        }
    }
}

/// What has been taken out so far, by its kind and its text.
#[derive(Default)]
struct Placeholders {
    numbers: HashMap<(Kind, String), usize>,
    counts: HashMap<Kind, usize>,
}

impl Placeholders {
    fn of(&mut self, kind: Kind, text: &str) -> String {
        let count = self.counts.entry(kind).or_default();
        let number = self
            .numbers
            .entry((kind, text.to_owned()))
            .or_insert_with(|| {
                *count += 1;
                *count
            });
        format!("<{}-{number}>", kind.label())
    }
}

/// Where a text comes from, which says what its quotes hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// The kernel and the service manager, which quote nothing that a person wrote.
    System,
    /// The services that join networks: what they quote is looked for everywhere else.
    Network,
    Program,
}

pub struct Redactor {
    url: Regex,
    email: Regex,
    path: Regex,
    windows_path: Regex,
    unit_of_path: Regex,
    secret: Regex,
    serial: Regex,
    hardware_address: Regex,
    interface: Regex,
    ipv6: Regex,
    ipv4: Regex,
    uuid: Regex,
    long_id: Regex,
    /// The model of a device, as the kernel looks for its driver.
    model: Regex,
    local_host: Regex,
    bluetooth: Regex,
    /// The names to look for, the longest first, since one may begin another.
    names: Vec<String>,
    any_name: Option<Regex>,
    placeholders: Placeholders,
}

impl Redactor {
    /// Takes out `names` wherever they are, with all that looks like something to take out.
    pub fn new(names: &[String]) -> Result<Self, regex::Error> {
        let mut redactor = Self {
            url: Regex::new(r#"\b([A-Za-z][A-Za-z0-9+.-]*)://[^\s'"`<>)\]]+"#)?,
            email: Regex::new(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+")?,
            path: Regex::new(r#"(?:^|[\s'"`=(\[:,])(/[^\s/'"`:,()\[\]][^\s'"`]*)"#)?,
            windows_path: Regex::new(r#"\b[A-Za-z]:\\[^'"`\n]*"#)?,
            // The service manager names the unit of a mount after its path.
            unit_of_path: Regex::new(
                r"\b(?:run-media|run-bathynomos-drives|var-lib-bathynomos|home|dev-disk-by)-[^\s']+",
            )?,
            secret: Regex::new(
                r#"(?i)\b(token|password|passphrase|psk|secret|passkey|cookie|authorization|api[_-]?key)(["']?\s*[=:]\s*["']?)((?:(?:bearer|basic)\s+)?[^\s"',;]+)"#,
            )?,
            serial: Regex::new(
                r#"(?i)\b(serial(?:[ _-]?(?:number|no))?["']?\s*[=:]\s*["']?)([^\s"',;]+)"#,
            )?,
            hardware_address: Regex::new(
                r"[0-9A-Fa-f]{2}(?:(?::[0-9A-Fa-f]{2}){5,}|(?:-[0-9A-Fa-f]{2}){5,}|(?:_[0-9A-Fa-f]{2}){5,})",
            )?,
            interface: Regex::new(r"\b(enx|wlx|wwx)([0-9a-f]{12})\b")?,
            ipv6: Regex::new(r"[0-9A-Fa-f]*:[0-9A-Fa-f:]*:(?:[0-9A-Fa-f:.]*[0-9A-Fa-f])?")?,
            ipv4: Regex::new(r"\d{1,3}(?:\.\d{1,3}){3}")?,
            uuid: Regex::new(r"[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}")?,
            long_id: Regex::new(r"[0-9A-Za-z_-]{32,}")?,
            model: Regex::new("^v(?:[0-9A-F]{4}){1,2}[dp][0-9A-F]{4}")?,
            local_host: Regex::new(
                r"\b[\w-]+(?:\.[\w-]+)*\.(?:local|lan|home|internal|box|arpa)\b",
            )?,
            // What a Bluetooth device calls itself, which its owner may have chosen.
            bluetooth: Regex::new(
                r"(input: )(.+)( as /devices/virtual/misc/uhid/)|(BLUETOOTH HID \S+ \S+ \[)(.+)(\] on )",
            )?,
            names: Vec::new(),
            any_name: None,
            placeholders: Placeholders::default(),
        };
        redactor.learn(names.iter().map(String::as_str))?;
        Ok(redactor)
    }

    /// Learns the names that the services of the network quote in `texts`.
    pub fn learn_quoted<'a>(
        &mut self,
        texts: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), regex::Error> {
        let mut names = Vec::new();
        for text in texts {
            in_quotes(text, |quoted| {
                if !is_plain(quoted) {
                    names.push(quoted.to_owned());
                }
                None
            });
        }
        self.learn(names.iter().map(String::as_str))
    }

    fn learn<'a>(&mut self, names: impl Iterator<Item = &'a str>) -> Result<(), regex::Error> {
        self.names.extend(
            names
                .map(str::trim)
                .filter(|name| name.chars().count() >= SHORTEST_NAME)
                .map(str::to_owned),
        );
        self.names
            .sort_by(|one, other| other.len().cmp(&one.len()).then_with(|| one.cmp(other)));
        self.names.dedup();
        if !self.names.is_empty() {
            let any: Vec<_> = self.names.iter().map(|name| regex::escape(name)).collect();
            self.any_name = Some(Regex::new(&any.join("|"))?);
        }
        Ok(())
    }

    /// The whole of `name`, which a program gives as the name of something.
    pub fn name(&mut self, name: &str) -> String {
        self.placeholders.of(Kind::Name, name)
    }

    /// `text` without what tells of a person or of one console.
    pub fn clean(&mut self, text: &str, source: Source) -> String {
        let known = &mut self.placeholders;
        let mut text = text.to_owned();
        if let Some(names) = &self.any_name {
            text = replace_words(names, &text, |name| Some(known.of(Kind::Name, name)));
        }
        let cleaned = self.bluetooth.replace_all(&text, |found: &Captures<'_>| {
            let part = |one: usize, other: usize| {
                let part = found.get(one).or_else(|| found.get(other));
                part.map_or("", |part| part.as_str())
            };
            let name = known.of(Kind::Name, part(2, 5));
            format!("{}{name}{}", part(1, 4), part(3, 6))
        });
        let cleaned = self.url.replace_all(&cleaned, |found: &Captures<'_>| {
            let address = known.of(Kind::Server, &found[0]);
            format!("{}://{address}", &found[1])
        });
        let cleaned = self.secret.replace_all(&cleaned, |found: &Captures<'_>| {
            format!(
                "{}{}{}",
                &found[1],
                &found[2],
                known.of(Kind::Secret, &found[3])
            )
        });
        let cleaned = self.serial.replace_all(&cleaned, |found: &Captures<'_>| {
            format!("{}{}", &found[1], known.of(Kind::Serial, &found[2]))
        });
        let mut text = replace_paths(&self.path, &cleaned, |path| known.of(Kind::Path, path));
        for (pattern, kind) in [
            (&self.windows_path, Kind::Path),
            (&self.unit_of_path, Kind::Path),
            (&self.email, Kind::Email),
        ] {
            let cleaned =
                pattern.replace_all(&text, |found: &Captures<'_>| known.of(kind, &found[0]));
            text = cleaned.into_owned();
        }
        text = replace_words(&self.hardware_address, &text, |address| {
            let digits = address.replace([':', '-', '_'], "").to_ascii_lowercase();
            Some(known.of(Kind::HardwareAddress, &digits))
        });
        let cleaned = self.interface.replace_all(&text, |found: &Captures<'_>| {
            format!(
                "{}{}",
                &found[1],
                known.of(Kind::HardwareAddress, &found[2])
            )
        });
        text = replace_words(&self.ipv6, &cleaned, |found| {
            let address: Ipv6Addr = found.parse().ok()?;
            (!address.is_unspecified() && !address.is_loopback())
                .then(|| known.of(Kind::IpAddress, &address.to_string()))
        });
        text = replace_words(&self.ipv4, &text, |found| {
            let address: Ipv4Addr = found.parse().ok()?;
            (!address.is_unspecified() && !address.is_loopback() && !address.is_broadcast())
                .then(|| known.of(Kind::IpAddress, found))
        });
        text = replace_words(&self.uuid, &text, |found| Some(known.of(Kind::Id, found)));
        text = replace_words(&self.long_id, &text, |found| {
            (is_id(found) && !self.model.is_match(found)).then(|| known.of(Kind::Id, found))
        });
        text = replace_words(&self.local_host, &text, |found| {
            Some(known.of(Kind::Server, found))
        });
        if source == Source::System {
            return text;
        }
        in_quotes(&text, |quoted| {
            (!is_plain(quoted) && !is_placeholder(quoted)).then(|| known.of(Kind::Name, quoted))
        })
    }
}

/// Whether `path` is one of a file that every console has.
fn is_of_the_system(path: &str) -> bool {
    let first = path.split('/').nth(1).unwrap_or_default();
    SYSTEM_DIRECTORIES.contains(&first)
        && !PLAYER_DIRECTORIES
            .iter()
            .any(|directory| path.contains(directory))
}

fn is_plain(quoted: &str) -> bool {
    quoted
        .split_whitespace()
        .all(|word| PLAIN_WORDS.contains(&word))
}

fn is_placeholder(text: &str) -> bool {
    text.strip_prefix('<')
        .and_then(|text| text.strip_suffix('>'))
        .is_some_and(|inside| !inside.contains(['<', '>']))
}

/// Whether a long word looks drawn or computed, unlike the name of a function or of a unit.
fn is_id(word: &str) -> bool {
    let digits = word.bytes().filter(u8::is_ascii_digit).count();
    let letters = word.bytes().filter(u8::is_ascii_alphabetic).count();
    !word.starts_with('_') && letters > 0 && digits * 10 >= word.len()
}

/// Replaces what `pattern` finds, except in the middle of a word.
fn replace_words(
    pattern: &Regex,
    text: &str,
    mut replacement: impl FnMut(&str) -> Option<String>,
) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut copied = 0;
    for found in pattern.find_iter(text) {
        let before = text[..found.start()].chars().next_back();
        let after = text[found.end()..].chars().next();
        if before.is_some_and(char::is_alphanumeric) || after.is_some_and(char::is_alphanumeric) {
            continue;
        }
        if let Some(new) = replacement(found.as_str()) {
            replaced.push_str(&text[copied..found.start()]);
            replaced.push_str(&new);
            copied = found.end();
        }
    }
    replaced.push_str(&text[copied..]);
    replaced
}

/// Replaces the paths that `start` finds the first word of, except those of the system. The
/// name of a file may have spaces: a path goes up to the quote that it is in, or else to
/// where a program says what is wrong with it.
fn replace_paths(start: &Regex, text: &str, mut replacement: impl FnMut(&str) -> String) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(word) = start.captures(rest).and_then(|found| found.get(1)) {
        let (before, path) = rest.split_at(word.start());
        replaced.push_str(before);
        if is_of_the_system(word.as_str()) {
            replaced.push_str(word.as_str());
            rest = &rest[word.end()..];
            continue;
        }
        let end = match before.chars().next_back() {
            Some(quote @ ('"' | '\'' | '`')) => path.find([quote, '\n']),
            _ => [": ", "\n", "\"", "'", "`"]
                .iter()
                .filter_map(|end| path.find(end))
                .min(),
        };
        let (path, after) = path.split_at(end.unwrap_or(path.len()));
        replaced.push_str(&replacement(path));
        rest = after;
    }
    replaced.push_str(rest);
    replaced
}

/// Replaces what is in quotes. An apostrophe in a word opens and closes nothing, and a quote
/// that nothing closes goes on to the end of its line.
fn in_quotes(text: &str, mut replacement: impl FnMut(&str) -> Option<String>) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(start) = rest.find(['"', '\'']) {
        let quote = if rest[start..].starts_with('"') {
            '"'
        } else {
            '\''
        };
        let opens = rest[..start]
            .chars()
            .next_back()
            .or(before)
            .is_none_or(|before| !before.is_alphanumeric());
        let (outside, inside) = rest.split_at(start + 1);
        replaced.push_str(outside);
        before = Some(quote);
        rest = inside;
        if opens {
            let end = end_of_quote(inside, quote);
            match replacement(&inside[..end]) {
                Some(new) => replaced.push_str(&new),
                None => replaced.push_str(&inside[..end]),
            }
            rest = &inside[end..];
            if rest.starts_with(quote) {
                replaced.push(quote);
                rest = &rest[1..];
            }
        }
    }
    replaced.push_str(rest);
    replaced
}

fn end_of_quote(inside: &str, quote: char) -> usize {
    let line = inside.find('\n').unwrap_or(inside.len());
    let mut escaped = false;
    for (at, character) in inside[..line].char_indices() {
        let closes =
            character == quote && !escaped && !inside[at + 1..].starts_with(char::is_alphanumeric);
        if closes {
            return at;
        }
        escaped = character == '\\' && !escaped;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), regex::Error>;

    fn clean(source: Source, text: &str) -> Result<String, regex::Error> {
        Ok(Redactor::new(&[])?.clean(text, source))
    }

    #[test]
    fn a_network_has_one_placeholder_everywhere() -> TestResult {
        let joins = "device (wlan0): Activation: starting connection 'Bob's \"Wi-Fi\" 5G' \
                     (0a1b2c3d-1111-2222-3333-444455556666)";
        let associates = "wlan0: SME: Trying to authenticate with 12:34:56:78:9a:bc \
                          (SSID='Bob's \"Wi-Fi\" 5G' freq=2412 MHz)";
        let mut redactor = Redactor::new(&[])?;
        redactor.learn_quoted([joins, associates])?;
        assert_eq!(
            redactor.clean(joins, Source::Network),
            "device (wlan0): Activation: starting connection '<name-1>' (<id-1>)"
        );
        assert_eq!(
            redactor.clean(associates, Source::Network),
            "wlan0: SME: Trying to authenticate with <hardware-address-1> \
             (SSID='<name-1>' freq=2412 MHz)"
        );
        assert_eq!(
            redactor.clean("joined Bob's \"Wi-Fi\" 5G.", Source::Program),
            "joined <name-1>."
        );
        Ok(())
    }

    #[test]
    fn what_a_service_says_of_its_state_stays() -> TestResult {
        for text in [
            "device (wlan0): state change: config -> need-auth (reason 'none', \
             managed-type: 'full')",
            "Config: added 'key_mgmt' value 'WPA-PSK WPA-PSK-SHA256 FT-PSK SAE'",
            "the game's unit can't start: it isn't there",
        ] {
            assert_eq!(clean(Source::Network, text)?, text);
        }
        Ok(())
    }

    #[test]
    fn the_names_that_the_shell_knows_are_found_without_quotes() -> TestResult {
        let names = ["Al", "Alice", "Alice B"].map(str::to_owned);
        let mut redactor = Redactor::new(&names)?;
        assert_eq!(
            redactor.clean("Alice and Alice B play Alices Al", Source::System),
            "<name-1> and <name-2> play Alices Al"
        );
        Ok(())
    }

    #[test]
    fn files_of_the_player_go_and_those_of_the_system_stay() -> TestResult {
        for (text, cleaned) in [
            (
                "cannot read /run/media/KEY/My Game (Europe).gba: not found",
                "cannot read <path-1>: not found",
            ),
            (
                "cannot open \"/var/lib/bathynomos/games/A: B.iso\"",
                "cannot open \"<path-1>\"",
            ),
            (
                "/usr/bin/engine loads /content/My Game, The.gba",
                "/usr/bin/engine loads <path-1>",
            ),
            ("opening Z:\\games\\My Game.exe", "opening <path-1>"),
            ("Mounted run-media-MY\\x20KEY.mount", "Mounted <path-1>"),
            (
                "found /dev/disk/by-id/ata-DISK_S1234 there",
                "found <path-1>",
            ),
            (
                "file:///run/media/KEY/a.zip is gone",
                "file://<server-1> is gone",
            ),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        for text in [
            "cannot read /usr/lib/bathynomos/engines/one.toml: not found",
            "input: Gamepad as /devices/pci0000:00/0000:00:14.0/usb1/input/input3",
            "60/120 frames and/or 30 / 40",
        ] {
            let cleaned = clean(Source::System, text)?;
            assert_eq!(cleaned, text);
        }
        Ok(())
    }

    #[test]
    fn addresses_go_and_what_looks_like_them_stays() -> TestResult {
        for (text, cleaned) in [
            (
                "wlxa0b1c2d3e4f5: link to A0-B1-C2-D3-E4-F5",
                "wlx<hardware-address-1>: link to <hardware-address-1>",
            ),
            (
                "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF: gone",
                "/org/bluez/hci0/dev_<hardware-address-1>: gone",
            ),
            (
                "address 192.168.1.20/24 from 192.168.1.1, fe80::1ff:fe23:4567:890a.",
                "address <ip-address-2>/24 from <ip-address-3>, <ip-address-1>.",
            ),
            (
                "asks https://user:word@example.org/a?key=1 and nas.local",
                "asks https://<server-1> and <server-2>",
            ),
            ("told bob@example.org", "told <email-1>"),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        for text in [
            "usb 0000:00:14.0: at 12:34:56, listens on 127.0.0.1 and ::1",
            "hid 0005:054C:0CE6.0003: version 1.2.3",
            "core::ptr::drop_in_place",
            "alias = \"pci:v00001002d0000163Fsv00001028sd00000123bc03sc00i00\"",
            "alias = \"usb:v1D6Bp0002d0606dc09dsc00dp01ic09isc00ip00in00\"",
        ] {
            assert_eq!(clean(Source::System, text)?, text);
        }
        Ok(())
    }

    #[test]
    fn identities_and_secrets_go() -> TestResult {
        for (text, cleaned) in [
            (
                "usb 1-1: SerialNumber: 4C53-0001",
                "usb 1-1: SerialNumber: <serial-1>",
            ),
            (
                "token=abc, psk: \"word\"",
                "token=<secret-1>, psk: \"<secret-2>\"",
            ),
            ("Authorization: Bearer abc.def", "Authorization: <secret-1>"),
            ("machine 0123456789abcdef0123456789abcdef", "machine <id-1>"),
            (
                "input: Zoe's headphones as /devices/virtual/misc/uhid/0005:054C:0CE6.0003/input",
                "input: <name-1> as /devices/virtual/misc/uhid/0005:054C:0CE6.0003/input",
            ),
            (
                "hid-generic 0005:054C:0CE6.0003: input,hidraw0: BLUETOOTH HID v1.00 Gamepad \
                 [Zoe's pad] on a0:b1:c2:d3:e4:f5",
                "hid-generic 0005:054C:0CE6.0003: input,hidraw0: BLUETOOTH HID v1.00 Gamepad \
                 [<name-1>] on <hardware-address-1>",
            ),
        ] {
            assert_eq!(clean(Source::System, text)?, cleaned);
        }
        let symbol = "#3 0x00 _ZN4core3ptr42drop_in_place17h0123456789abcdefE (bathynomos-shell)";
        assert_eq!(clean(Source::System, symbol)?, symbol);
        Ok(())
    }

    #[test]
    fn a_quote_that_nothing_closes_hides_the_rest_of_its_line() -> TestResult {
        assert_eq!(
            clean(Source::Program, "opens \"My Ga\nand goes on")?,
            "opens \"<name-1>\nand goes on"
        );
        assert_eq!(
            clean(Source::Program, r#"Save("a \" quote", 3)"#)?,
            r#"Save("<name-1>", 3)"#
        );
        Ok(())
    }
}
