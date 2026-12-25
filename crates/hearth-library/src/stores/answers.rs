//! Reading what the program of a store answers, which comes from outside
//! (`protocols/store.md`).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hearth_games::{is_bidi_format, is_storable};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tracing::warn;

use super::{StoreError, StoreWork};
use crate::title;
use crate::tree;

/// Longest name of a store's, in characters.
const NAME_LIMIT: usize = 200;

const GAMES_LIMIT: usize = 20_000;
const ADD_ONS_LIMIT: usize = 2_000;

/// Most of the folders of a save, and of the programs that a game needs.
const PARTS_LIMIT: usize = 32;

/// Most arguments of a program, and their bytes in all.
const ARGUMENTS_LIMIT: usize = 256;
const ARGUMENTS_SIZE_LIMIT: usize = 32 * 1024;

const ADDRESS_LIMIT: usize = 2048;

/// Largest text of a token, in bytes.
const TOKEN_LIMIT: usize = 4096;

/// Why a request came to nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Refusal {
    /// The session ended, and another may do.
    Expired,
    Store(StoreError),
}

impl Refusal {
    /// The failure of this name in the contract.
    fn named(name: &str) -> Self {
        Self::Store(match name {
            "expired" => return Self::Expired,
            "network" => StoreError::Network,
            "signed-out" => StoreError::SignedOut,
            "refused" => StoreError::Refused,
            "missing" => StoreError::Missing,
            "not-owned" => StoreError::NotOwned,
            "not-released" => StoreError::NotReleased,
            "other-store" => StoreError::OtherStore,
            "other-engine" => StoreError::OtherEngine,
            "no-saves" => StoreError::NoSaves,
            "changed" => StoreError::Changed,
            "damaged" => StoreError::Damaged,
            "no-room" => StoreError::NoRoom,
            "unknown-request" => StoreError::UnknownRequest,
            _ => StoreError::Failed,
        })
    }
}

impl From<io::Error> for Refusal {
    fn from(error: io::Error) -> Self {
        Self::Store(error.into())
    }
}

impl From<Refusal> for StoreError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            // Also with a new one.
            Refusal::Expired => Self::SignedOut,
            Refusal::Store(error) => error,
        }
    }
}

/// An answer that breaks the contract. It quotes nothing of it, which may hold a secret.
#[derive(Debug, thiserror::Error)]
#[error("a store answered what it may not: {0}")]
pub(super) struct Wrong(String);

impl From<Wrong> for StoreError {
    fn from(wrong: Wrong) -> Self {
        warn!("{wrong}");
        Self::Failed
    }
}

type Result<T> = std::result::Result<T, Wrong>;

fn need(holds: bool, fault: &str) -> Result<()> {
    if holds {
        Ok(())
    } else {
        Err(Wrong(fault.to_owned()))
    }
}

/// What a program says before its last line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Line {
    Left(StoreWork),
    Progress(f64),
}

/// The answers of a program, as they come, and then the last one.
#[derive(Debug, Default)]
pub(super) struct Answers {
    line: Option<Line>,
    end: Option<std::result::Result<Map<String, Value>, Refusal>>,
}

impl Answers {
    /// Reads a line, and gives it when others may follow. Those after the last are nothing.
    pub fn read(&mut self, line: &[u8]) -> Option<&Line> {
        if self.end.is_some() {
            return None;
        }
        match parsed(line) {
            Ok(Parsed::Line(line)) => {
                self.line = Some(line);
                return self.line.as_ref();
            }
            Ok(Parsed::Unknown) => {}
            Ok(Parsed::End(end)) => self.end = Some(end),
            Err(wrong) => self.end = Some(Err(Refusal::Store(wrong.into()))),
        }
        None
    }

    /// The answers, unless the last one is a failure or did not come.
    pub fn ended(self) -> std::result::Result<Self, Refusal> {
        match self.end {
            Some(Err(refusal)) => Err(refusal),
            Some(Ok(_)) => Ok(self),
            None => {
                let wrong = Wrong("the last line is missing".to_owned());
                Err(Refusal::Store(wrong.into()))
            }
        }
    }

    fn done<T: DeserializeOwned>(self) -> Result<T> {
        let done = self.end.and_then(std::result::Result::ok);
        decoded(Value::Object(done.unwrap_or_default()))
    }

    pub fn account(self) -> std::result::Result<StoreAccount, StoreError> {
        #[derive(Deserialize)]
        struct Raw {
            account: String,
            name: String,
        }
        let raw: Raw = self.done()?;
        Ok(StoreAccount {
            id: name("account", raw.account)?,
            name: title::sanitize(&raw.name),
        })
    }

    pub fn games(self) -> Result<Vec<StoreGame>> {
        #[derive(Deserialize)]
        struct Raw {
            games: Vec<Value>,
        }
        let raw: Raw = self.done()?;
        need(raw.games.len() <= GAMES_LIMIT, "there are too many games")?;
        let all = raw.games.len();
        let mut seen = HashSet::new();
        let games: Vec<_> = raw
            .games
            .into_iter()
            .filter_map(|entry| game(entry).ok())
            .filter(|game| seen.insert(game.id.clone()))
            .collect();
        if games.len() < all {
            warn!(count = all - games.len(), "leaving games out of a list");
        }
        Ok(games)
    }

    /// What was installed in `directory`.
    pub fn install(self, directory: &Path) -> Result<StoreInstall> {
        StoreInstall::read(self.done()?, directory)
    }

    pub fn token_arguments(self) -> Result<Vec<ArgumentTemplate>> {
        #[derive(Deserialize)]
        struct Raw {
            arguments: Vec<String>,
        }
        templates(self.done::<Raw>()?.arguments)
    }

    /// The name of a save. A store has to say when it has none.
    pub fn save(self) -> Result<Option<String>> {
        Ok(self.save_state()?.map(|save| save.name))
    }

    /// The save that a store holds. A store has to say when it has none.
    pub fn save_state(self) -> Result<Option<StoreSave>> {
        let mut done: Map<String, Value> = self.done()?;
        let save = done
            .remove("save")
            .ok_or_else(|| Wrong("there is no word of a save".to_owned()))?;
        let Some(save) = decoded(save)? else {
            return Ok(None);
        };
        let written: Option<u64> = done.remove("written").map(decoded).transpose()?.flatten();
        Ok(Some(StoreSave {
            name: name("save", save)?,
            written: written
                .and_then(|written| UNIX_EPOCH.checked_add(Duration::from_secs(written))),
        }))
    }
}

enum Parsed {
    Line(Line),
    End(std::result::Result<Map<String, Value>, Refusal>),
    /// Of a later contract.
    Unknown,
}

fn parsed(line: &[u8]) -> Result<Parsed> {
    let mut line: Map<String, Value> =
        serde_json::from_slice(line).map_err(|error| malformed(&error))?;
    if let Some(done) = line.remove("done") {
        return Ok(Parsed::End(Ok(decoded(done)?)));
    }
    if let Some(error) = line.remove("error") {
        return Ok(Parsed::End(Err(Refusal::named(&decoded::<String>(error)?))));
    }
    if let Some(progress) = line.remove("progress") {
        let progress: f64 = decoded(progress)?;
        need(
            (0.0..=1.0).contains(&progress),
            "the progress is not from 0 to 1",
        )?;
        return Ok(Parsed::Line(Line::Progress(progress)));
    }
    if !line.contains_key("download") {
        return Ok(Parsed::Unknown);
    }
    #[derive(Deserialize)]
    struct Raw {
        download: u64,
        written: u64,
        installed: u64,
    }
    let left: Raw = decoded(Value::Object(line))?;
    Ok(Parsed::Line(Line::Left(StoreWork {
        download: left.download,
        written: left.written,
        installed: left.installed,
    })))
}

fn decoded<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| malformed(&error))
}

/// The text of the error would quote the answer.
fn malformed(error: &serde_json::Error) -> Wrong {
    Wrong(format!("it is malformed ({:?})", error.classify()))
}

/// A name that only the store reads.
fn name(at: &str, name: String) -> Result<String> {
    let is_shown = |c: char| !c.is_control() && !is_bidi_format(c);
    need(
        !name.trim().is_empty() && name.chars().count() <= NAME_LIMIT && name.chars().all(is_shown),
        &format!("{at} is no name"),
    )?;
    Ok(name)
}

/// A title for people, which must say something.
fn title(text: &str) -> Result<String> {
    let title = title::sanitize(text);
    need(!title.is_empty(), "a title is empty")?;
    Ok(title)
}

fn arguments(arguments: Vec<String>) -> Result<Vec<String>> {
    let size: usize = arguments.iter().map(String::len).sum();
    need(
        arguments.len() <= ARGUMENTS_LIMIT
            && size <= ARGUMENTS_SIZE_LIMIT
            && !arguments.iter().any(|text| text.contains(char::is_control)),
        "the arguments of a program are too long, or do not show",
    )?;
    Ok(arguments)
}

fn templates(texts: Vec<String>) -> Result<Vec<ArgumentTemplate>> {
    Ok(arguments(texts)?
        .into_iter()
        .map(ArgumentTemplate)
        .collect())
}

/// Whether `path` below `directory` is of a kind, and no link leads there.
fn is_there(directory: &Path, path: &str, is_kind: fn(&fs::FileType) -> bool) -> bool {
    let (folder, name) = tree::split(path);
    is_storable(path)
        && tree::find(directory, folder).is_some_and(|folder| {
            fs::symlink_metadata(folder.join(name)).is_ok_and(|found| is_kind(&found.file_type()))
        })
}

fn game(entry: Value) -> Result<StoreGame> {
    #[derive(Deserialize)]
    struct Raw {
        id: String,
        title: String,
        version: Option<String>,
        cover: Option<String>,
        #[serde(default = "yes")]
        playable: bool,
        #[serde(default = "yes")]
        offline: bool,
        other_store: Option<String>,
        #[serde(default)]
        add_ons: Vec<Value>,
    }
    const fn yes() -> bool {
        true
    }
    let raw: Raw = decoded(entry)?;
    Ok(StoreGame {
        id: name("id", raw.id)?,
        title: title(&raw.title)?,
        version: raw
            .version
            .map(|version| name("version", version))
            .transpose()?,
        cover: raw.cover.filter(|cover| {
            cover.starts_with("https://")
                && cover.len() <= ADDRESS_LIMIT
                && !cover.contains(|c: char| c.is_control() || c.is_whitespace())
        }),
        is_playable: raw.playable,
        plays_offline: raw.offline,
        other_store: raw.other_store.map(|store| title(&store)).transpose()?,
        add_ons: add_ons(raw.add_ons)?,
    })
}

fn add_ons(entries: Vec<Value>) -> Result<Vec<StoreAddOn>> {
    need(entries.len() <= ADD_ONS_LIMIT, "there are too many add-ons")?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| add_on(entry).ok())
        .collect())
}

fn add_on(entry: Value) -> Result<StoreAddOn> {
    #[derive(Deserialize)]
    struct Raw {
        id: String,
        title: String,
        version: Option<String>,
        #[serde(default)]
        installed: bool,
    }
    let raw: Raw = decoded(entry)?;
    Ok(StoreAddOn {
        id: name("id", raw.id)?,
        title: title(&raw.title)?,
        version: raw
            .version
            .map(|version| name("version", version))
            .transpose()?,
        is_installed: raw.installed,
    })
}

#[derive(Deserialize)]
struct RawProgram {
    program: String,
    #[serde(default)]
    arguments: Vec<String>,
}

#[derive(Deserialize)]
struct RawFolder {
    #[serde(rename = "in")]
    root: SaveRoot,
    path: String,
}

/// The account that signed in.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StoreAccount {
    /// Its number at the store.
    pub id: String,
    /// The name of the player there, which may be empty.
    pub name: String,
}

/// A game of the account.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct StoreGame {
    /// The store's name for it.
    pub id: String,
    pub title: String,
    /// What the store publishes now, if it says.
    pub version: Option<String>,
    /// The `https` address of its cover.
    pub cover: Option<String>,
    /// Whether there is a version for Windows.
    pub is_playable: bool,
    /// Whether the store lets it start without the internet.
    pub plays_offline: bool,
    /// The store whose program it needs, if it is not this one.
    pub other_store: Option<String>,
    pub add_ons: Vec<StoreAddOn>,
}

/// What the account owns beside a game.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct StoreAddOn {
    pub id: String,
    pub title: String,
    pub version: Option<String>,
    /// Whether it was installed with the game. The list of games does not tell.
    pub is_installed: bool,
}

/// A game that a store installed. Its paths are relative to its directory.
#[derive(Clone, PartialEq, Debug)]
pub struct StoreInstall {
    pub version: String,
    /// That version, as people read it.
    pub version_name: Option<String>,
    /// What starts it, if the store says.
    pub program: Option<StoreProgram>,
    /// Where it starts, rather than where the program is.
    pub working_directory: Option<String>,
    /// What installs the libraries of Windows it needs.
    pub needs: Vec<StoreProgram>,
    pub add_ons: Vec<StoreAddOn>,
    /// The folders of its saves, by the store's name for each.
    pub saves: BTreeMap<String, SaveFolder>,
    /// What a start without the network adds to the arguments.
    pub offline_arguments: Vec<ArgumentTemplate>,
    /// For a game that takes other arguments with the network.
    pub token: Option<StoreToken>,
    /// All of this as the store said it, for a file that keeps it.
    pub(super) answer: Map<String, Value>,
}

impl StoreInstall {
    /// What the program of a store answered of the game in `directory`, or a file that keeps
    /// this answer.
    pub(super) fn read(answer: Map<String, Value>, directory: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct Raw {
            version: String,
            version_name: Option<String>,
            program: Option<String>,
            #[serde(default)]
            arguments: Vec<String>,
            working_directory: Option<String>,
            #[serde(default)]
            needs: Vec<RawProgram>,
            #[serde(default)]
            add_ons: Vec<Value>,
            #[serde(default)]
            saves: BTreeMap<String, RawFolder>,
            #[serde(default)]
            offline_arguments: Vec<String>,
            token: Option<Map<String, Value>>,
        }
        let raw: Raw = decoded(Value::Object(answer.clone()))?;
        need(
            raw.needs.len().max(raw.saves.len()) <= PARTS_LIMIT,
            "there are too many programs or folders",
        )?;
        let working_directory = raw.working_directory.filter(|_| raw.program.is_some());
        let program = raw
            .program
            .map(|program| StoreProgram::new(directory, program, raw.arguments))
            .transpose()?;
        if let Some(folder) = &working_directory {
            need(
                is_there(directory, folder, fs::FileType::is_dir),
                "the directory to start in is not there",
            )?;
        }
        Ok(Self {
            version: name("version", raw.version)?,
            version_name: raw.version_name.map(|name| title::sanitize(&name)),
            program,
            working_directory,
            needs: raw
                .needs
                .into_iter()
                .map(|need| StoreProgram::new(directory, need.program, need.arguments))
                .collect::<Result<_>>()?,
            add_ons: add_ons(raw.add_ons)?,
            saves: raw
                .saves
                .into_iter()
                .map(|(key, folder)| {
                    need(
                        is_storable(&key) && !key.contains('/'),
                        "a folder of the saves has a bad name",
                    )?;
                    need(
                        is_storable(&folder.path)
                            || (folder.root, folder.path.as_str()) == (SaveRoot::Game, "."),
                        "a folder of the saves has a bad path",
                    )?;
                    let folder = SaveFolder {
                        root: folder.root,
                        path: folder.path,
                    };
                    Ok((key, folder))
                })
                .collect::<Result<_>>()?,
            offline_arguments: templates(raw.offline_arguments)?,
            token: raw.token.map(StoreToken::new).transpose()?,
            answer,
        })
    }
}

/// A program of a game, a file that is there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StoreProgram {
    pub path: String,
    pub arguments: Vec<String>,
}

impl StoreProgram {
    fn new(directory: &Path, path: String, texts: Vec<String>) -> Result<Self> {
        need(
            is_there(directory, &path, fs::FileType::is_file),
            "a program is not in the game",
        )?;
        Ok(Self {
            path,
            arguments: arguments(texts)?,
        })
    }
}

/// A save that a store holds.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct StoreSave {
    /// The same name for the same save.
    pub name: String,
    /// When it was written, if the store says so. Only the player makes something of it.
    pub written: Option<SystemTime>,
}

/// A folder of the saves of a game.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SaveFolder {
    pub root: SaveRoot,
    /// Of plain names, or `.` for the directory of the game itself.
    pub path: String,
}

/// What the path of a [`SaveFolder`] is below.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SaveRoot {
    /// The directory of the game.
    Game,
    /// That of its user of Windows.
    User,
}

/// An argument that depends on who plays, and where.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ArgumentTemplate(String);

impl ArgumentTemplate {
    /// The argument for the profile named `player`, in a language, with the path at which the
    /// game finds the proof of its ownership.
    pub fn fill(&self, player: &str, language: &str, proof: &str) -> String {
        let mut text = String::new();
        let mut rest = self.0.as_str();
        while let Some(start) = rest.find('{') {
            text.push_str(&rest[..start]);
            rest = &rest[start..];
            let value = [
                ("{player}", player),
                ("{language}", language),
                ("{proof}", proof),
            ]
            .into_iter()
            .find_map(|(name, value)| Some((value, rest.strip_prefix(name)?)));
            let (value, after) = value.unwrap_or(rest.split_at(1));
            text.push_str(value);
            rest = after;
        }
        text + rest
    }

    pub(super) fn names_proof(&self) -> bool {
        self.0.contains("{proof}")
    }
}

/// What a store wants back to give the arguments of a start with the network. Nobody else
/// reads it.
#[derive(Clone, PartialEq, Debug)]
pub struct StoreToken(Map<String, Value>);

impl StoreToken {
    fn new(token: Map<String, Value>) -> Result<Self> {
        let token = Self(token);
        need(token.text().len() <= TOKEN_LIMIT, "a token is too long")?;
        Ok(token)
    }

    pub(super) fn as_value(&self) -> Value {
        Value::Object(self.0.clone())
    }

    fn text(&self) -> String {
        self.as_value().to_string()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// What a program that says these lines is taken to answer.
    fn answers(lines: &[Value]) -> std::result::Result<Answers, Refusal> {
        let mut answers = Answers::default();
        for line in lines {
            answers.read(line.to_string().as_bytes());
        }
        answers.ended()
    }

    fn done(done: Value) -> std::result::Result<Answers, StoreError> {
        Ok(answers(&[json!({ "done": done })])?)
    }

    #[test]
    fn the_last_line_is_the_answer() -> TestResult {
        let mut heard = Answers::default();
        let left = json!({"download": 1, "written": 2, "installed": 3, "later": true});
        let work = StoreWork {
            download: 1,
            written: 2,
            installed: 3,
        };
        let mut read = |line: Value| heard.read(line.to_string().as_bytes()).copied();
        assert_eq!(read(left), Some(Line::Left(work)));
        assert_eq!(read(json!({"progress": 0.5})), Some(Line::Progress(0.5)));
        assert_eq!(read(json!({"of a later contract": 1})), None);
        assert_eq!(read(json!({"done": {"save": "a"}})), None);
        assert_eq!(read(json!({"progress": 0.5})), None);
        assert_eq!(read(json!({"error": "refused"})), None);
        assert_eq!(
            heard.ended().map_err(StoreError::from)?.save()?.as_deref(),
            Some("a")
        );

        for (name, refusal) in [
            ("expired", Refusal::Expired),
            ("changed", Refusal::Store(StoreError::Changed)),
            ("made up", Refusal::Store(StoreError::Failed)),
        ] {
            assert_eq!(answers(&[json!({ "error": name })]).err(), Some(refusal));
        }
        Ok(())
    }

    #[test]
    fn what_is_no_answer_is_a_failure() {
        let failed = Some(Refusal::Store(StoreError::Failed));
        assert_eq!(answers(&[]).err(), failed);
        for line in [
            json!([]),
            json!({"done": 1}),
            json!({"error": {}}),
            json!({"progress": 1.5}),
            json!({"download": -1, "written": 0, "installed": 0}),
        ] {
            assert_eq!(
                answers(&[line.clone(), json!({"done": {}})]).err(),
                failed,
                "{line}"
            );
        }
        let mut heard = Answers::default();
        heard.read(b"Traceback (most recent call last):");
        assert_eq!(heard.ended().err(), failed);
    }

    #[test]
    fn a_game_that_breaks_the_rules_is_left_out_of_the_list() -> TestResult {
        let long = "x".repeat(NAME_LIMIT + 1);
        let games = done(json!({"games": [
            {"id": "quest", "title": " The\nQuest ", "version": "2", "offline": false,
             "cover": "https://example.org/quest.jpg", "later": 1,
             "add_ons": [{"id": "", "title": "No name"}, {"id": "a", "title": "Armour"}]},
            {"id": "quest", "title": "The same again"},
            {"id": "a\u{202e}b", "title": "Reversed"},
            {"id": long, "title": "Long"},
            {"id": "untitled", "title": "\n"},
            {"title": "Without id"},
            {"id": "plain", "title": "Plain", "version": null, "cover": "http://example.org"},
        ]}))?
        .games()?;
        let [quest, plain] = games.as_slice() else {
            return Err(format!("{games:?}").into());
        };
        assert_eq!(quest.title, "The Quest");
        assert_eq!(quest.version.as_deref(), Some("2"));
        assert!(quest.is_playable && !quest.plays_offline);
        assert_eq!(
            quest.cover.as_deref(),
            Some("https://example.org/quest.jpg")
        );
        assert_eq!(quest.add_ons.len(), 1);
        assert_eq!((plain.version.as_ref(), plain.cover.as_ref()), (None, None));
        assert!(plain.is_playable && plain.plays_offline);
        Ok(())
    }

    #[test]
    fn what_an_installation_names_is_in_the_game() -> TestResult {
        let root = tempfile::tempdir()?;
        let game = root.path().join("game");
        fs::create_dir_all(game.join("bin"))?;
        fs::write(game.join("bin/quest.exe"), "")?;
        fs::write(root.path().join("outside.exe"), "")?;
        std::os::unix::fs::symlink("..", game.join("up"))?;
        std::os::unix::fs::symlink("bin/quest.exe", game.join("link.exe"))?;

        let install = done(json!({
            "version": "2", "program": "bin/quest.exe", "arguments": ["-a", "b c"],
            "working_directory": "bin",
            "needs": [{"program": "bin/quest.exe", "arguments": []}],
            "saves": {"saves": {"in": "user", "path": "Documents/Quest"}},
            "offline_arguments": ["-user={player}"],
            "token": {"item": 1},
        }))?
        .install(&game)?;
        let program = install.program.ok_or("no program")?;
        assert_eq!(program.path, "bin/quest.exe");
        assert_eq!(program.arguments, ["-a", "b c"]);
        assert_eq!(install.needs.len(), 1);
        assert_eq!(install.saves["saves"].root, SaveRoot::User);
        assert_eq!(install.token.ok_or("no token")?.text(), r#"{"item":1}"#);

        let long = "x".repeat(ARGUMENTS_SIZE_LIMIT + 1);
        for (key, value) in [
            ("program", json!("bin")),
            ("program", json!("bin/missing.exe")),
            ("program", json!("BIN/quest.exe")),
            ("program", json!("../outside.exe")),
            ("program", json!("up/outside.exe")),
            ("program", json!("link.exe")),
            ("program", json!(root.path().join("outside.exe"))),
            ("offline_arguments", json!(["a\nb"])),
            ("offline_arguments", json!([long])),
            ("needs", json!([{"program": "bin/missing.exe"}])),
            ("saves", json!({"saves": {"in": "user", "path": "../.."}})),
            ("saves", json!({"saves": {"in": "home", "path": "a"}})),
            ("saves", json!({"saves": {"in": "user", "path": "."}})),
            ("saves", json!({"../saves": {"in": "game", "path": "a"}})),
            ("token", json!({"item": long})),
            ("version", json!("")),
        ] {
            let mut answer = json!({"version": "2"});
            answer[key] = value.clone();
            assert!(done(answer)?.install(&game).is_err(), "{key}: {value}");
        }
        let directory = json!({
            "version": "2", "program": "bin/quest.exe", "working_directory": "up",
        });
        assert!(done(directory)?.install(&game).is_err());
        Ok(())
    }

    #[test]
    fn a_game_can_be_installed_without_its_program_being_known() -> TestResult {
        let game = tempfile::tempdir()?;
        let install = done(json!({
            "version": "2", "program": null, "arguments": ["-a"], "working_directory": "bin",
            "saves": {"saves": {"in": "game", "path": "."}},
        }))?
        .install(game.path())?;
        assert_eq!((install.program, install.working_directory), (None, None));
        assert_eq!(install.saves["saves"].path, ".");
        Ok(())
    }

    #[test]
    fn what_a_store_answers_is_not_quoted() -> TestResult {
        let wrong = done(json!({"arguments": "-code=secret"}))?.token_arguments();
        let line = parsed(br#"{"error": 1, "secret"}"#);
        for wrong in [wrong.err(), line.err()] {
            let wrong = wrong.ok_or("no failure")?.to_string();
            assert!(!wrong.contains("secret"), "{wrong}");
        }
        Ok(())
    }

    #[test]
    fn a_store_says_when_it_holds_no_save() -> TestResult {
        assert_eq!(done(json!({"save": null}))?.save()?, None);
        assert!(done(json!({}))?.save().is_err());
        assert!(done(json!({"save": ""}))?.save().is_err());
        Ok(())
    }

    #[test]
    fn an_argument_is_filled_once() {
        let filled =
            |text: &str| ArgumentTemplate(text.to_owned()).fill("Ana {proof}", "fr", "Z:\\proof");
        assert_eq!(filled("-name={player}"), "-name=Ana {proof}");
        assert_eq!(filled("{language}{proof}"), "frZ:\\proof");
        assert_eq!(filled("{other} {"), "{other} {");
        assert_eq!(filled("é"), "é");
    }
}
