//! What GOG says of a game, in a note that its installers leave beside it: which programs
//! start the game, and which one opens a window before it
//! ([ADR 0054](../../../docs/adr/0054-installers-of-windows-games.md#what-it-leaves)).

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use serde::Deserialize;
use tracing::debug;

use crate::format;

/// Most of a note that is read. Those seen take a few kilobytes.
const NOTE_LIMIT: u64 = 1 << 20;

/// Whether a file of this name is such a note, as `goggame-1234567890.info`.
pub(crate) fn is_note(name: &str) -> bool {
    let name = name.to_lowercase();
    name.starts_with("goggame-") && format::extension_of(&name).as_deref() == Some("info")
}

/// The programs of a game, by their paths below what its installer wrote, lowercase. In their
/// order, the notes of games come before those of their extensions.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct StoreNote {
    is_extension: bool,
    /// The one that opens a window from which the game is started.
    launcher: String,
    /// Those that start a game, which need neither arguments nor another folder than theirs,
    /// in the order of the store.
    games: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    #[serde(default)]
    game_id: String,
    /// The game that an extension goes into, or the game itself.
    #[serde(default)]
    root_game_id: String,
    #[serde(default)]
    play_tasks: Vec<Task>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    #[serde(default)]
    category: String,
    #[serde(default)]
    is_primary: bool,
    #[serde(default)]
    path: String,
    #[serde(default)]
    working_dir: String,
    #[serde(default)]
    arguments: String,
}

impl StoreNote {
    /// The note at `path`, in the folder `folder` of what the installer wrote; `None` if it
    /// cannot be read, or tells of no launcher.
    pub(crate) fn read(path: &Path, folder: &str) -> Option<Self> {
        let mut text = Vec::new();
        File::open(path)
            .and_then(|file| file.take(NOTE_LIMIT).read_to_end(&mut text))
            .ok()?;
        Self::parse(&text, folder)
    }

    fn parse(text: &[u8], folder: &str) -> Option<Self> {
        let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
        let note: Note = serde_json::from_slice(text)
            .inspect_err(|error| debug!(folder, %error, "passing over the note of a store"))
            .ok()?;
        let below = |path: &str| {
            let path = path.replace('\\', "/");
            format!("{folder}/{}", path.trim_matches('/')).to_lowercase()
        };
        let launcher = note
            .play_tasks
            .iter()
            .find(|task| task.is_primary && task.category == "launcher")?;
        let games = note
            .play_tasks
            .iter()
            .filter(|task| task.category == "game" && task.arguments.is_empty())
            .filter(|task| {
                let program = below(&task.path);
                let of_program = program.rsplit_once('/').map(|(folder, _)| folder);
                task.working_dir.is_empty() || of_program == Some(&below(&task.working_dir))
            })
            .map(|task| below(&task.path))
            .collect();
        Some(Self {
            is_extension: note.game_id != note.root_game_id,
            launcher: below(&launcher.path),
            games,
        })
    }

    /// The first of `programs` that starts a game, if `program` is the launcher before it.
    pub(crate) fn past<'a>(
        &self,
        program: &str,
        programs: impl Iterator<Item = &'a str> + Clone,
    ) -> Option<&'a str> {
        if program.to_lowercase() != self.launcher {
            return None;
        }
        self.games
            .iter()
            .find_map(|game| programs.clone().find(|path| path.to_lowercase() == *game))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = r#"{"gameId": "1", "rootGameId": "1", "playTasks": [
        {"category": "launcher", "isPrimary": true, "path": "bin\\Launcher.exe", "type": "FileTask"},
        {"category": "game", "path": "bin\\old.exe", "arguments": "-old"},
        {"category": "game", "path": "bin\\far.exe", "workingDir": "data"},
        {"category": "game", "path": "bin/Quest.exe", "workingDir": "bin"},
        {"category": "game", "path": "Island.exe"},
        {"category": "document", "link": "https://example.org/"}
    ]}"#;

    #[test]
    fn the_first_game_that_needs_nothing_else_is_past_the_launcher() {
        let text = format!("\u{feff}{NOTE}");
        let note = StoreNote::parse(text.as_bytes(), "drive_c/Quest");
        let past = |program: &str, programs: &[&'static str]| {
            note.as_ref()?.past(program, programs.iter().copied())
        };
        let quest = "drive_c/Quest/bin/quest.exe";
        let all = [
            "drive_c/Quest/island.exe",
            "drive_c/Quest/bin/old.exe",
            "drive_c/Quest/bin/far.exe",
            quest,
        ];
        let launcher = "drive_c/Quest/bin/launcher.exe";
        assert_eq!(past(launcher, &all), Some(quest));
        assert_eq!(past(launcher, &all[..1]), Some(all[0]));
        assert_eq!(past(launcher, &all[1..3]), None);
        assert_eq!(past("drive_c/Quest/other.exe", &all), None);
    }

    #[test]
    fn a_game_comes_before_its_extension() {
        let extension = NOTE.replacen("\"1\"", "\"0\"", 1).replace("Launcher", "A");
        let mut notes = [&extension, NOTE].map(|text| StoreNote::parse(text.as_bytes(), "a"));
        notes.sort();
        let order = notes.map(|note| note.is_some_and(|note| note.is_extension));
        assert_eq!(order, [false, true]);
    }

    #[test]
    fn a_note_without_a_launcher_says_nothing() {
        let alone = NOTE.replace("launcher", "game");
        for text in [&alone, "{}", "[", ""] {
            assert_eq!(StoreNote::parse(text.as_bytes(), "drive_c/Quest"), None);
        }
        assert!(is_note("goggame-1.info") && !is_note("goggame-1.ico") && !is_note("a.info"));
    }
}
