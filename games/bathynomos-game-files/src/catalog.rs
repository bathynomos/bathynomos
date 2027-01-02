//! Titles of known games, from the catalog files of the image.
//!
//! The catalog of a system is `<dir>/<system id>.dat`, a clrmamepro DAT as published by
//! libretro-database (`metadat/no-intro`): one `game` block per release, each naming its
//! files with their SHA-1. A game file is identified by the SHA-1 of its whole content. A disc
//! also has the code of its game at its start, which the catalog has in its serial.
//! See [ADR 0018](../../../docs/adr/0018-game-library.md).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bathynomos_id::SystemId;
use tracing::warn;

use crate::title;

pub type Sha1 = [u8; 20];

/// The names of a catalog.
#[derive(Default)]
struct Names {
    by_sha1: HashMap<Sha1, String>,
    /// Cleaned for display. `None` for a code that games of other titles have too.
    by_code: HashMap<[u8; CODE], Option<String>>,
}

/// The length of the code of a game, a word of a serial such as `RVL-RSPE-USA`.
const CODE: usize = 4;

/// The catalogs of a directory, each read on first use.
pub struct Catalog {
    dir: PathBuf,
    systems: HashMap<SystemId, Names>,
}

impl Catalog {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            systems: HashMap::new(),
        }
    }

    /// The title of the game file of `system` whose SHA-1 is `sha1`, cleaned for display.
    pub fn title(&mut self, system: SystemId, sha1: &Sha1) -> Option<String> {
        let names = self.of(system);
        names.by_sha1.get(sha1).map(|name| title::clean(name))
    }

    /// The title of the game of `system` whose discs have this code, if it is the only one.
    pub fn title_of_code(&mut self, system: SystemId, code: [u8; CODE]) -> Option<String> {
        self.of(system).by_code.get(&code).cloned().flatten()
    }

    /// Whether there is a catalog for `system`.
    pub fn has(&mut self, system: SystemId) -> bool {
        !self.of(system).by_sha1.is_empty()
    }

    fn of(&mut self, system: SystemId) -> &Names {
        let dir = &self.dir;
        self.systems
            .entry(system)
            .or_insert_with(|| load(&dir.join(format!("{system}.dat"))))
    }
}

/// Reads one catalog. A missing catalog is empty; an unreadable one is logged and empty.
fn load(path: &Path) -> Names {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Names::default(),
        Err(error) => {
            warn!(path = %path.display(), %error, "cannot read a catalog");
            Names::default()
        }
    }
}

/// The game name of every file listed in a DAT, by SHA-1 and by code. Blocks other than `game`, and
/// files without a valid SHA-1, are skipped; a malformed DAT yields what was read before
/// the fault.
fn parse(text: &str) -> Names {
    let mut names = Names::default();
    let mut tokens = Tokens(text);
    while let Some(token) = tokens.next() {
        match token {
            Token::Word("game") => {
                if tokens.next() != Some(Token::Open) {
                    break;
                }
                let Some(game) = parse_game(&mut tokens) else {
                    break;
                };
                if game.name.is_empty() {
                    continue;
                }
                for sha1 in game.files {
                    names.by_sha1.insert(sha1, game.name.clone());
                }
                // Discs of one game, or versions of it, share a code.
                if let Some(code) = game.code {
                    let title = Some(title::clean(&game.name));
                    let known = names.by_code.entry(code).or_insert_with(|| title.clone());
                    if *known != title {
                        *known = None;
                    }
                }
            }
            Token::Open if !skip_block(&mut tokens) => break,
            _ => {}
        }
    }
    names
}

struct Game {
    name: String,
    code: Option<[u8; CODE]>,
    files: Vec<Sha1>,
}

/// Reads a `game` block after its opening parenthesis, through its closing one.
fn parse_game(tokens: &mut Tokens<'_>) -> Option<Game> {
    let mut name = None;
    let mut code = None;
    let mut files = Vec::new();
    loop {
        match tokens.next()? {
            Token::Close => break,
            Token::Word("name") => name = Some(tokens.next()?.text()?.to_owned()),
            Token::Word("serial") => code = code_in(tokens.next()?.text()?),
            Token::Word("rom") => {
                if tokens.next()? != Token::Open {
                    return None;
                }
                files.extend(parse_rom(tokens)?);
            }
            Token::Open if !skip_block(tokens) => return None,
            _ => {}
        }
    }
    Some(Game {
        name: name.unwrap_or_default(),
        code,
        files,
    })
}

fn code_in(serial: &str) -> Option<[u8; CODE]> {
    let mut words = serial.split('-').map(str::as_bytes);
    words.find_map(|word| word.try_into().ok())
}

/// Reads a `rom` block after its opening parenthesis and returns its SHA-1, if valid.
fn parse_rom(tokens: &mut Tokens<'_>) -> Option<Option<Sha1>> {
    let mut sha1 = None;
    loop {
        match tokens.next()? {
            Token::Close => return Some(sha1),
            Token::Word("sha1") => sha1 = parse_sha1(tokens.next()?.text()?),
            Token::Open => return None,
            _ => {}
        }
    }
}

/// Skips a block after its opening parenthesis. False when the text ends inside it.
fn skip_block(tokens: &mut Tokens<'_>) -> bool {
    let mut depth = 1usize;
    while depth > 0 {
        match tokens.next() {
            Some(Token::Open) => depth += 1,
            Some(Token::Close) => depth -= 1,
            Some(_) => {}
            None => return false,
        }
    }
    true
}

fn parse_sha1(hex: &str) -> Option<Sha1> {
    if hex.len() != 40 {
        return None;
    }
    let mut sha1 = [0; 20];
    for (byte, pair) in sha1.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        let digit = |c: u8| (c as char).to_digit(16);
        *byte = u8::try_from(digit(pair[0])? << 4 | digit(pair[1])?).ok()?;
    }
    Some(sha1)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token<'a> {
    Open,
    Close,
    Word(&'a str),
    Quoted(&'a str),
}

impl<'a> Token<'a> {
    /// The value of a word or a quoted string.
    fn text(self) -> Option<&'a str> {
        match self {
            Self::Word(text) | Self::Quoted(text) => Some(text),
            Self::Open | Self::Close => None,
        }
    }
}

/// Tokens of a clrmamepro DAT: parentheses, quoted strings (no escapes) and words
/// separated by white space.
struct Tokens<'a>(&'a str);

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let text = self.0.trim_start();
        let mut chars = text.chars();
        let token = match chars.next()? {
            '(' => {
                self.0 = &text[1..];
                Token::Open
            }
            ')' => {
                self.0 = &text[1..];
                Token::Close
            }
            '"' => {
                let rest = &text[1..];
                let end = rest.find('"').unwrap_or(rest.len());
                self.0 = rest.get(end + 1..).unwrap_or("");
                Token::Quoted(&rest[..end])
            }
            _ => {
                let end = text
                    .find(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '"')
                    .unwrap_or(text.len());
                self.0 = &text[end..];
                Token::Word(&text[..end])
            }
        };
        Some(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAT: &str = r#"clrmamepro (
	name "Nintendo - Super Nintendo Entertainment System"
	version "2026.11.14"
)

game (
	name "Legend of Zelda, The - A Link to the Past (USA)"
	region "USA"
	rom ( name "Legend of Zelda, The - A Link to the Past (USA).sfc" size 1048576 crc 777AAC2F sha1 6D4F8B7E4A8C1D2E3F405162738495A6B7C8D9E0 )
)
game (
	name "Two Files (Europe)"
	rom ( name "a.sfc" size 1 sha1 0000000000000000000000000000000000000001 )
	rom ( name "b.sfc" size 1 sha1 0000000000000000000000000000000000000002 )
)
game (
	name "Bad Hash"
	rom ( name "c.sfc" size 1 sha1 XYZ )
)
"#;

    fn sha1(hex: &str) -> Sha1 {
        parse_sha1(hex).unwrap_or_default()
    }

    #[test]
    fn parses_every_file_of_every_game() {
        let names = parse(DAT).by_sha1;
        assert_eq!(names.len(), 3);
        assert_eq!(
            names
                .get(&sha1("6d4f8b7e4a8c1d2e3f405162738495a6b7c8d9e0"))
                .map(String::as_str),
            Some("Legend of Zelda, The - A Link to the Past (USA)")
        );
        assert_eq!(
            names
                .get(&sha1("0000000000000000000000000000000000000002"))
                .map(String::as_str),
            Some("Two Files (Europe)")
        );
    }

    #[test]
    fn stops_at_a_fault_and_keeps_what_was_read() {
        let truncated = &DAT[..DAT.find("Bad Hash").unwrap_or(DAT.len()) + 4];
        assert_eq!(parse(truncated).by_sha1.len(), 3);
        assert!(parse("game ( name \"x\" rom ( sha1").by_sha1.is_empty());
        assert!(parse(")))(((").by_sha1.is_empty());
        assert!(parse("").by_sha1.is_empty());
    }

    #[test]
    fn survives_every_truncation() {
        for end in (0..DAT.len()).filter(|&end| DAT.is_char_boundary(end)) {
            let names = parse(&DAT[..end]).by_sha1;
            assert!(names.len() <= 3);
        }
    }

    #[test]
    fn title_reads_the_system_catalog_once_and_cleans_the_name() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("snes.dat"), DAT)?;
        let mut catalog = Catalog::new(dir.path());
        let zelda = sha1("6D4F8B7E4A8C1D2E3F405162738495A6B7C8D9E0");
        assert_eq!(
            catalog.title(SystemId::Snes, &zelda).as_deref(),
            Some("The Legend of Zelda - A Link to the Past")
        );
        fs::remove_file(dir.path().join("snes.dat"))?;
        assert!(catalog.title(SystemId::Snes, &zelda).is_some());
        assert_eq!(catalog.title(SystemId::Nes, &zelda), None);
        Ok(())
    }

    #[test]
    fn a_disc_is_known_by_its_code() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let discs = r#"
game ( name "Star Quest (Europe) (Disc 1)" serial "DL-DOL-GSQP-0-EUR" )
game ( name "Star Quest (Europe) (Disc 2)" serial "DL-DOL-GSQP-1-EUR" )
game ( name "No Code" serial "DL-DOL" )
game ( name "Night Race (USA)" serial "DL-DOL-GNRE-USA" )
game ( name "Night Race Plus (USA)" serial "DL-DOL-GNRE-USA" )
"#;
        fs::write(dir.path().join("gc.dat"), discs)?;
        let mut catalog = Catalog::new(dir.path());
        let title = catalog.title_of_code(SystemId::Gc, *b"GSQP");
        assert_eq!(title.as_deref(), Some("Star Quest"));
        assert_eq!(catalog.title_of_code(SystemId::Gc, *b"GSQE"), None);
        assert_eq!(catalog.title_of_code(SystemId::Gc, *b"GNRE"), None);
        Ok(())
    }
}
