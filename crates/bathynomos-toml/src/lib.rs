//! Reading TOML from anywhere, within bounds: manifests of engines, recipes and packages.

use serde::de::Error as _;
use toml_parser::Source;
use toml_parser::lexer::{Token, TokenKind};

/// Most inline tables in one another; the formats have two.
const NESTING_LIMIT: usize = 2;

/// Reads a TOML text from anywhere. The parser limits the inline tables in one another, and
/// the parts of a key, but not what they make together: a few kilobytes can nest thousands of
/// tables, too deep for the stack of a thread. It also goes on after a bracket that closes
/// nothing, with the tables still open.
pub fn read_toml(text: &str) -> Result<toml::Table, toml::de::Error> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_too_deep_for_the_stack_are_refused() {
        let key = ["a"; 79].join(".");
        let nested = |depth: usize| {
            let open = format!("{{ {key} = ").repeat(depth);
            let (arrays, end) = ("[".repeat(78 - depth), "]".repeat(78 - depth));
            let close = "}".repeat(depth);
            format!("format = 1\n[{key}]\n{key} = {open}{arrays}1{end}{close}")
        };
        for (depth, is_read) in [(0, true), (2, true), (3, false), (78, false)] {
            assert_eq!(read_toml(&nested(depth)).is_ok(), is_read, "{depth}");
        }
        // The parser goes on after a bracket that closes nothing, with the tables still open.
        for open in [format!("{{ {key} = [ }}, "), format!("{{ [ }} ] {key} = ")] {
            assert!(read_toml(&format!("a = {}", open.repeat(39))).is_err());
        }
    }
}
