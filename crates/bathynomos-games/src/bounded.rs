//! Reading the manifests of engines, and other TOML from anywhere, within bounds.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use serde::de::Error as _;
use toml_parser::Source;
use toml_parser::lexer::{Token, TokenKind};

use crate::manifest::ManifestError;

/// Most inline tables in one another; the formats have two.
const NESTING_LIMIT: usize = 2;

/// Largest manifest of an engine, in bytes.
const MANIFEST_LIMIT: u64 = 64 * 1024;

/// Reads a TOML text from anywhere. The parser limits the inline tables in one another, and
/// the parts of a key, but not what they make together: a few kilobytes can nest thousands of
/// tables, too deep for the stack of a thread. It also goes on after a bracket that closes
/// nothing, with the tables still open.
pub fn read_toml(text: &str) -> std::result::Result<toml::Table, toml::de::Error> {
    let mut open = Vec::new();
    let mut tables = 0;
    let refused = |token: &Token, reason| {
        let line = 1 + text[..token.span().start()].matches('\n').count();
        toml::de::Error::custom(format!("line {line}: {reason}"))
    };
    for token in Source::new(text).lex() {
        let opening = match token.kind() {
            bracket @ (TokenKind::LeftCurlyBracket | TokenKind::LeftSquareBracket) => {
                open.push(bracket);
                tables += usize::from(bracket == TokenKind::LeftCurlyBracket);
                if tables > NESTING_LIMIT {
                    return Err(refused(&token, "too many tables in one another"));
                }
                continue;
            }
            TokenKind::RightCurlyBracket => TokenKind::LeftCurlyBracket,
            TokenKind::RightSquareBracket => TokenKind::LeftSquareBracket,
            _ => continue,
        };
        if open.pop() != Some(opening) {
            return Err(refused(&token, "a bracket closes nothing"));
        }
        tables -= usize::from(opening == TokenKind::LeftCurlyBracket);
    }
    toml::from_str(text)
}

/// The text of the manifest of an engine in the file at `path`, within its limit.
pub(crate) fn read_manifest_file(path: &Path) -> Result<String, ManifestError> {
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(MANIFEST_LIMIT + 1).read_to_string(&mut text))
        .map_err(|error| ManifestError::Unreadable(error.to_string()))?;
    if text.len() as u64 > MANIFEST_LIMIT {
        return Err(ManifestError::Syntax(format!(
            "it is over {MANIFEST_LIMIT} bytes"
        )));
    }
    Ok(text)
}
