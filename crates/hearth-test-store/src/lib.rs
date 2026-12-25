//! Test support: a store of games made for the tests (`protocols/store.md`). This is its
//! server, which the tests run and change; `src/main.rs` is the program that Hearth runs.
//!
//! The server speaks plain HTTP on this machine, one request for each connection. The only
//! games it has are those that a test gives it.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

/// The variable that tells the program where the server is.
pub const ADDRESS: &str = "TEST_STORE_ADDRESS";

/// The one code that signs in, and the account and the player it signs in.
pub const CODE: &str = "open";
pub const ACCOUNT: &str = "1234";
pub const PLAYER: &str = "Ana";

/// A session, as the server gives it.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Session {
    pub access: String,
    pub renewal: String,
}

/// A version of a game, as the server describes it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Published {
    pub files: Vec<PublishedFile>,
    /// What the program answers once they are installed.
    pub answer: Map<String, Value>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PublishedFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

/// The digest of `content`, in hexadecimal.
pub fn digest(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

struct Game {
    title: String,
    answer: Map<String, Value>,
    files: BTreeMap<String, Vec<u8>>,
}

#[derive(Default)]
struct Shelves {
    games: BTreeMap<String, Game>,
    saves: BTreeMap<String, String>,
    session: Session,
    sessions: u32,
    /// Bytes of games that are still sent before the connection of each request is cut.
    allowance: Option<u64>,
    /// Bytes of games after which each session ends, the present one first.
    session_ends: VecDeque<u64>,
    damaged: Vec<String>,
    sent: u64,
}

/// A server that runs until the test ends.
pub struct Server {
    address: SocketAddr,
    shelves: Arc<Mutex<Shelves>>,
}

fn lock(shelves: &Mutex<Shelves>) -> MutexGuard<'_, Shelves> {
    shelves.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let shelves = Arc::<Mutex<Shelves>>::default();
        let served = shelves.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let served = served.clone();
                // A client that leaves is no fault of the server.
                thread::spawn(move || drop(serve(stream, &served)));
            }
        });
        Ok(Self { address, shelves })
    }

    /// For the variable [`ADDRESS`].
    pub fn address(&self) -> String {
        self.address.to_string()
    }

    /// Publishes a version of a game, in the place of the one before. `answer` is what the
    /// program answers of it beside its version.
    pub fn publish(&self, id: &str, title: &str, files: &[(&str, &[u8])], answer: Value) {
        let game = Game {
            title: title.to_owned(),
            answer: answer.as_object().cloned().unwrap_or_default(),
            files: files
                .iter()
                .map(|&(path, content)| (path.to_owned(), content.to_vec()))
                .collect(),
        };
        lock(&self.shelves).games.insert(id.to_owned(), game);
    }

    /// The save that the server holds of a game: the text of each file.
    pub fn save(&self, id: &str) -> Option<BTreeMap<String, String>> {
        serde_json::from_str(lock(&self.shelves).saves.get(id)?).ok()
    }

    /// Holds this save of a game, as if another machine had sent it.
    pub fn hold_save(&self, id: &str, files: &[(&str, &str)]) {
        let files: BTreeMap<_, _> = files.iter().copied().collect();
        let mut shelves = lock(&self.shelves);
        shelves
            .saves
            .insert(id.to_owned(), json!(files).to_string());
    }

    /// Ends the session, which can still be renewed.
    pub fn end_session(&self) {
        lock(&self.shelves).session.access.clear();
    }

    /// Ends the session for good.
    pub fn forget_session(&self) {
        lock(&self.shelves).session = Session::default();
    }

    /// Sends `bytes` more of games, then cuts each connection that asks for some.
    pub fn cut_after(&self, bytes: u64) {
        lock(&self.shelves).allowance = Some(bytes);
    }

    /// Ends the session, which can be renewed, once the first of `bytes` more of games were
    /// sent, then the next session after the next of them.
    pub fn end_sessions_after(&self, bytes: &[u64]) {
        lock(&self.shelves).session_ends = bytes.iter().copied().collect();
    }

    /// Sends whole games again.
    pub fn repair(&self) {
        let mut shelves = lock(&self.shelves);
        shelves.allowance = None;
        shelves.damaged.clear();
    }

    /// Sends wrong bytes for the file `path` of every game.
    pub fn damage(&self, path: &str) {
        lock(&self.shelves).damaged.push(path.to_owned());
    }

    /// Bytes of games that were sent since the last call.
    pub fn sent(&self) -> u64 {
        std::mem::take(&mut lock(&self.shelves).sent)
    }

    /// Whether a session is open.
    pub fn has_session(&self) -> bool {
        lock(&self.shelves).session != Session::default()
    }
}

/// What a client asks.
struct Asked {
    method: String,
    path: String,
    session: String,
    /// The first byte it wants of a file.
    from: usize,
    body: String,
}

impl Asked {
    fn read(stream: &TcpStream) -> io::Result<Self> {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut words = line.split_whitespace().map(str::to_owned);
        let mut asked = Self {
            method: words.next().unwrap_or_default(),
            path: words.next().unwrap_or_default(),
            session: String::new(),
            from: 0,
            body: String::new(),
        };
        let mut length = 0;
        loop {
            line.clear();
            reader.read_line(&mut line)?;
            let Some((name, value)) = line.trim_end().split_once(": ") else {
                break;
            };
            match name {
                "Session" => value.clone_into(&mut asked.session),
                "From" => asked.from = value.parse().unwrap_or_default(),
                "Content-Length" => length = value.parse().unwrap_or_default(),
                _ => {}
            }
        }
        reader.take(length).read_to_string(&mut asked.body)?;
        Ok(asked)
    }
}

fn serve(mut stream: TcpStream, shelves: &Mutex<Shelves>) -> io::Result<()> {
    let asked = Asked::read(&stream)?;
    let (status, content, sent) = lock(shelves).answer(&asked);
    write!(
        stream,
        "HTTP/1.1 {status} Answer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    stream.write_all(&content[..sent.unwrap_or(content.len())])
}

impl Shelves {
    /// The status, the content, and how much of it is sent before the connection is cut.
    fn answer(&mut self, asked: &Asked) -> (u16, Vec<u8>, Option<usize>) {
        let whole = |status: u16, answer: Value| (status, answer.to_string().into_bytes(), None);
        let missing = || whole(404, Value::Null);
        let path: Vec<_> = asked.path.trim_start_matches('/').splitn(3, '/').collect();
        match (asked.method.as_str(), path.as_slice()) {
            ("POST", ["session"]) if asked.body == CODE => return whole(200, self.open_session()),
            ("POST", ["session"]) => return whole(403, Value::Null),
            ("PUT", ["session"]) => {
                let is_known = !asked.body.is_empty() && asked.body == self.session.renewal;
                return if is_known {
                    whole(200, self.open_session())
                } else {
                    whole(403, Value::Null)
                };
            }
            _ => {}
        }
        if asked.session.is_empty() || asked.session != self.session.access {
            return whole(401, Value::Null);
        }
        match (asked.method.as_str(), path.as_slice()) {
            ("DELETE", ["session"]) => {
                self.session = Session::default();
                whole(200, Value::Null)
            }
            ("GET", ["games"]) => {
                let games = self.games.iter();
                whole(200, games.map(|(id, game)| game.entry(id)).collect())
            }
            ("GET", ["games", id]) => match self.games.get(*id) {
                Some(game) => whole(200, json!(game.published())),
                None => missing(),
            },
            ("GET", ["games", id, file]) => self.send(id, file, asked.from),
            ("GET", ["saves", id]) => match self.saves.get(*id) {
                Some(save) => (200, save.clone().into_bytes(), None),
                None => missing(),
            },
            ("PUT", ["saves", id]) => {
                self.saves.insert((*id).to_owned(), asked.body.clone());
                whole(200, Value::Null)
            }
            _ => missing(),
        }
    }

    fn open_session(&mut self) -> Value {
        self.sessions += 1;
        self.session = Session {
            access: format!("access-{}", self.sessions),
            renewal: format!("renewal-{}", self.sessions),
        };
        json!(self.session)
    }

    fn send(&mut self, id: &str, file: &str, from: usize) -> (u16, Vec<u8>, Option<usize>) {
        let Some(content) = self.games.get(id).and_then(|game| game.files.get(file)) else {
            return (404, Vec::new(), None);
        };
        let mut content = content.get(from..).unwrap_or_default().to_vec();
        if self.damaged.iter().any(|path| path == file)
            && let Some(last) = content.last_mut()
        {
            *last ^= 1;
        }
        let mut sent = content.len();
        if let Some(allowance) = &mut self.allowance {
            sent = sent.min(usize::try_from(*allowance).unwrap_or(usize::MAX));
            *allowance -= sent as u64;
        }
        if let Some(end) = self.session_ends.front_mut() {
            *end = end.saturating_sub(sent as u64);
            if *end == 0 {
                self.session_ends.pop_front();
                self.session.access.clear();
            }
        }
        self.sent += sent as u64;
        (200, content, Some(sent))
    }
}

impl Game {
    /// Its version is a digest of all it holds.
    fn version(&self) -> String {
        let files = self.published_files();
        digest(json!([files, self.answer]).to_string().as_bytes())
    }

    fn entry(&self, id: &str) -> Value {
        json!({
            "id": id,
            "title": self.title,
            "version": self.version(),
            "cover": format!("https://example.org/{id}.png"),
        })
    }

    fn published_files(&self) -> Vec<PublishedFile> {
        self.files
            .iter()
            .map(|(path, content)| PublishedFile {
                path: path.clone(),
                size: content.len() as u64,
                sha256: digest(content),
            })
            .collect()
    }

    fn published(&self) -> Published {
        let mut answer = self.answer.clone();
        answer.insert("version".to_owned(), self.version().into());
        Published {
            files: self.published_files(),
            answer,
        }
    }
}
