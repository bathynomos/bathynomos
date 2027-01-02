//! What the console asks of a program that finds covers, and what it answers
//! (`protocols/cover-source.md`): a [`Request`] in JSON on its standard input, then an
//! [`Answer`] in JSON on each line of its standard output, the last one an [`Answer::End`].

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One thing to do, for which the program is started.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The player's own key, for a source that asks for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Where the program writes pictures.
    pub directory: PathBuf,
    pub task: Task,
}

/// Without the key, so that no log has it.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("directory", &self.directory)
            .field("task", &self.task)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    /// Find the games of this title, each an [`Answer::Game`].
    Search { title: String },
    /// Find the covers of a game, by its id: each an [`Answer::Cover`], then an
    /// [`Answer::Preview`] as each small picture is in the directory.
    List { game: String },
    /// Bring a cover whole, by its id: an [`Answer::Picture`] once it is in the directory.
    Fetch { cover: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    Game(Game),
    Cover(Cover),
    Preview {
        /// The id of the cover.
        cover: String,
        /// The name of the file in the directory.
        file: String,
    },
    Picture {
        /// The name of the file in the directory.
        file: String,
    },
    End(End),
}

/// A game that the source knows, the likeliest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    /// Means something to the source alone.
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
}

/// A cover of a game, the best for a square tile first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    /// Means something to the source alone.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// How the task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum End {
    /// All of it is done, or there is nothing to find.
    Done,
    /// No answer, or none that makes sense.
    Unreachable,
    /// The source asks to be left alone for a while, or has a failure of its own.
    Busy,
    /// The key is missing, or is not one that the source accepts.
    Key,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_of_the_protocol_are_read() -> Result<(), serde_json::Error> {
        let request = Request {
            key: Some("secret".to_owned()),
            directory: "/run/covers".into(),
            task: Task::Search {
                title: "Night Orchard".to_owned(),
            },
        };
        let text = r#"{"key":"secret","directory":"/run/covers","task":{"search":{"title":"Night Orchard"}}}"#;
        assert_eq!(serde_json::from_str::<Request>(text)?, request);
        assert_eq!(serde_json::to_string(&request)?, text);
        assert!(!format!("{request:?}").contains("secret"));

        for (line, answer) in [
            (
                r#"{"game":{"id":"5254","title":"Night Orchard","year":2001}}"#,
                Answer::Game(Game {
                    id: "5254".to_owned(),
                    title: "Night Orchard".to_owned(),
                    year: Some(2001),
                }),
            ),
            (
                r#"{"cover":{"id":"80","author":"moonfern"}}"#,
                Answer::Cover(Cover {
                    id: "80".to_owned(),
                    author: Some("moonfern".to_owned()),
                }),
            ),
            (
                r#"{"preview":{"cover":"80","file":"0.jpg"}}"#,
                Answer::Preview {
                    cover: "80".to_owned(),
                    file: "0.jpg".to_owned(),
                },
            ),
            (
                r#"{"picture":{"file":"cover.png"}}"#,
                Answer::Picture {
                    file: "cover.png".to_owned(),
                },
            ),
            (r#"{"end":"done"}"#, Answer::End(End::Done)),
        ] {
            assert_eq!(serde_json::from_str::<Answer>(line)?, answer);
            assert_eq!(serde_json::to_string(&answer)?, line);
        }
        Ok(())
    }
}
