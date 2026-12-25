//! hearth-test-store: the program of the store made for the tests, which answers one request
//! as `protocols/store.md` says. Its server is in `src/lib.rs`.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead as _, BufReader, ErrorKind, Read, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use hearth_test_store::{ACCOUNT, ADDRESS, PLAYER, Published, PublishedFile, Session, digest};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

const TIMEOUT: Duration = Duration::from_secs(10);

/// How much of a file is written between two reports.
const STEP: usize = 64 * 1024;

/// The folder of the saves of every game.
const SAVES: &str = "saves";

/// A failure of the contract, or what went wrong for the journal.
enum Failure {
    Named(&'static str),
    Unexpected(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        Self::Unexpected(error.into())
    }
}

type Result<T> = std::result::Result<T, Failure>;

fn say(line: &Value) {
    println!("{line}");
}

fn main() -> ExitCode {
    let answer = answer().unwrap_or_else(|failure| match failure {
        Failure::Named(name) => json!({ "error": name }),
        Failure::Unexpected(error) => {
            eprintln!("{error:#}");
            json!({ "error": "unexpected" })
        }
    });
    say(&answer);
    ExitCode::SUCCESS
}

fn answer() -> Result<Value> {
    let request: Map<String, Value> = serde_json::from_reader(io::stdin())?;
    let text = |key: &str| {
        let value = request.get(key).and_then(Value::as_str);
        value.ok_or_else(|| anyhow::anyhow!("the request has no {key}"))
    };
    let store = Store::open()?;
    let done = match text("request")? {
        "sign-in" => store.sign_in(text("code")?)?,
        "sign-out" => store.sign_out()?,
        "renew" => store.renew()?,
        "list" => json!({ "games": store.get::<Value>("/games")? }),
        "install" => store.install(
            text("game")?,
            Path::new(text("directory")?),
            Path::new(text("record")?),
        )?,
        "token" => store.token(&request["token"], Path::new(text("proof")?))?,
        "save-state" => {
            let save = store.held(text("game")?)?.map(|save| name_of(&save));
            json!({ "save": save, "written": 1_700_000_000 })
        }
        "fetch-save" => {
            store.fetch_save(text("game")?, text("save")?, Path::new(text("directory")?))?
        }
        "send-save" => store.send_save(text("game")?, Path::new(text("directory")?))?,
        _ => return Err(Failure::Named("unknown-request")),
    };
    Ok(json!({ "done": done }))
}

struct Store {
    address: String,
    session_file: PathBuf,
}

impl Store {
    fn open() -> Result<Self> {
        let state = std::env::var_os("HEARTH_STORE_STATE").unwrap_or_default();
        Ok(Self {
            address: std::env::var(ADDRESS)?,
            session_file: PathBuf::from(state).join("session.json"),
        })
    }

    fn session(&self) -> Result<Session> {
        match fs::read(&self.session_file) {
            Err(error) if error.kind() == ErrorKind::NotFound => Err(Failure::Named("signed-out")),
            session => Ok(serde_json::from_slice(&session?)?),
        }
    }

    /// Asks the server. `refused` is the failure when it forbids it.
    fn ask(
        &self,
        method: &str,
        path: &str,
        headers: &str,
        body: &str,
        refused: &'static str,
    ) -> Result<Whole> {
        let lost = |_| Failure::Named("network");
        let mut stream = TcpStream::connect(&self.address).map_err(lost)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nContent-Length: {}\r\n{headers}\r\n{body}",
            body.len()
        )
        .map_err(lost)?;
        let mut answer = BufReader::new(stream);
        let mut line = String::new();
        answer.read_line(&mut line).map_err(lost)?;
        let status = line.split(' ').nth(1).unwrap_or_default().to_owned();
        let mut length = 0;
        while line != "\r\n" {
            line.clear();
            if answer.read_line(&mut line).map_err(lost)? == 0 {
                return Err(Failure::Named("network"));
            }
            if let Some(value) = line.strip_prefix("Content-Length: ") {
                length = value.trim_end().parse()?;
            }
        }
        match status.as_str() {
            "200" => Ok(Whole {
                content: answer,
                left: length,
            }),
            "401" => Err(Failure::Named("expired")),
            "403" => Err(Failure::Named(refused)),
            "404" => Err(Failure::Named("missing")),
            _ => Err(anyhow::anyhow!("the server answered {status}").into()),
        }
    }

    fn ask_signed(&self, method: &str, path: &str, from: u64, body: &str) -> Result<Whole> {
        let session = self.session()?.access;
        let headers = format!("Session: {session}\r\nFrom: {from}\r\n");
        self.ask(method, path, &headers, body, "refused")
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        read(self.ask_signed("GET", path, 0, "")?)
    }

    fn keep(&self, session: &Session) -> Result<()> {
        Ok(replace(&self.session_file, &serde_json::to_vec(session)?)?)
    }

    fn sign_in(&self, code: &str) -> Result<Value> {
        self.keep(&read(self.ask("POST", "/session", "", code, "refused")?)?)?;
        Ok(json!({ "account": ACCOUNT, "name": PLAYER }))
    }

    fn renew(&self) -> Result<Value> {
        let renewal = self.session()?.renewal;
        self.keep(&read(self.ask(
            "PUT",
            "/session",
            "",
            &renewal,
            "signed-out",
        )?)?)?;
        Ok(json!({}))
    }

    fn sign_out(&self) -> Result<Value> {
        // Without a network the session is only forgotten here.
        let _ = self.ask_signed("DELETE", "/session", 0, "");
        remove_file(&self.session_file)?;
        Ok(json!({}))
    }

    /// Brings `directory` to what the server publishes. New files wait beside it until
    /// all of them are there, each by a name of its path and its digest. `record` has the digest of each file.
    fn install(&self, game: &str, directory: &Path, record: &Path) -> Result<Value> {
        let published: Published = self.get(&format!("/games/{game}"))?;
        let known: BTreeMap<String, String> = match fs::read(record) {
            Ok(record) => serde_json::from_slice(&record)?,
            Err(_) => BTreeMap::new(),
        };
        let staging = record.with_extension("staging");
        fs::create_dir_all(&staging)?;
        let mut changed = Vec::new();
        for file in &published.files {
            let path = directory.join(&file.path);
            let is_there = match known.get(&file.path) {
                Some(digest) => *digest == file.sha256 && path.is_file(),
                None => fs::read(&path).is_ok_and(|content| digest(&content) == file.sha256),
            };
            if !is_there {
                changed.push(file);
            }
        }
        let size = |files: &mut dyn Iterator<Item = &PublishedFile>| -> u64 {
            files.map(|file| file.size).sum()
        };
        let staged = |file: &PublishedFile| {
            staging.join(digest(format!("{}/{}", file.sha256, file.path).as_bytes()))
        };
        let present =
            |file: &PublishedFile| fs::metadata(staged(file)).map_or(0, |staged| staged.len());
        let left = size(&mut changed.iter().copied())
            - changed.iter().map(|file| present(file)).sum::<u64>();
        let installed = size(&mut published.files.iter());
        say(&json!({ "download": left, "written": left, "installed": installed }));

        let mut done = 0;
        for file in &changed {
            let from = present(file);
            let path = format!("/games/{game}/{}", file.path);
            let staged = staged(file);
            let mut target = OpenOptions::new().create(true).append(true).open(&staged)?;
            let mut content = self.ask_signed("GET", &path, from, "")?;
            let mut some = vec![0; STEP];
            loop {
                let length = content
                    .read(&mut some)
                    .map_err(|_| Failure::Named("network"))?;
                if length == 0 {
                    break;
                }
                target.write_all(&some[..length])?;
                done += length as u64;
                #[expect(clippy::cast_precision_loss, reason = "a share needs no more")]
                say(&json!({ "progress": done as f64 / left.max(done) as f64 }));
            }
            if digest(&fs::read(&staged)?) != file.sha256 {
                fs::remove_file(staged)?;
                return Err(Failure::Named("damaged"));
            }
            target.sync_all()?;
        }

        for file in changed {
            let path = directory.join(&file.path);
            fs::create_dir_all(path.parent().unwrap_or(directory))?;
            fs::rename(staged(file), path)?;
        }
        let kept: BTreeMap<_, _> = published
            .files
            .iter()
            .map(|file| (&file.path, &file.sha256))
            .collect();
        for path in known.keys().filter(|path| !kept.contains_key(path)) {
            remove_file(&directory.join(path))?;
        }
        replace(record, &serde_json::to_vec(&kept)?)?;
        fs::remove_dir_all(staging)?;
        Ok(Value::Object(published.answer))
    }

    fn token(&self, token: &Value, proof: &Path) -> Result<Value> {
        let session = self.session()?.access;
        // The server says whether the session still holds.
        self.get::<Value>("/games")?;
        fs::write(proof, token["item"].to_string())?;
        Ok(json!({ "arguments": [format!("-token={session}"), "-proof={proof}"] }))
    }

    /// The save that the server holds: a JSON object with the text of each file.
    fn held(&self, game: &str) -> Result<Option<String>> {
        match self.ask_signed("GET", &format!("/{SAVES}/{game}"), 0, "") {
            Err(Failure::Named("missing")) => Ok(None),
            save => Ok(Some(io::read_to_string(save?)?)),
        }
    }

    fn fetch_save(&self, game: &str, save: &str, directory: &Path) -> Result<Value> {
        let held = self.held(game)?;
        let held = held.filter(|held| name_of(held) == save);
        let held = held.ok_or(Failure::Named("changed"))?;
        let folder = directory.join(SAVES);
        fs::create_dir(&folder)?;
        for (name, text) in serde_json::from_str::<BTreeMap<String, String>>(&held)? {
            fs::write(folder.join(name), text)?;
        }
        Ok(json!({ "save": save }))
    }

    fn send_save(&self, game: &str, directory: &Path) -> Result<Value> {
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(directory.join(SAVES)).into_iter().flatten() {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            files.insert(name, fs::read_to_string(entry.path())?);
        }
        if files.is_empty() {
            return Ok(json!({ "save": null }));
        }
        let save = serde_json::to_string(&files)?;
        self.ask_signed("PUT", &format!("/{SAVES}/{game}"), 0, &save)?;
        Ok(json!({ "save": name_of(&save) }))
    }
}

/// Writes a file whole or not at all.
fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    let beside = path.with_extension("new");
    let mut file = File::create(&beside)?;
    file.write_all(content)?;
    file.sync_all()?;
    fs::rename(beside, path)
}

/// Removes a file, unless a request that was ended did.
fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn name_of(save: &str) -> String {
    digest(save.as_bytes())
}

fn read<T: DeserializeOwned>(content: impl Read) -> Result<T> {
    Ok(serde_json::from_str(&io::read_to_string(content)?)?)
}

/// What the server announced, whose lack is an error.
struct Whole {
    content: BufReader<TcpStream>,
    left: u64,
}

impl Read for Whole {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = (&mut self.content).take(self.left).read(buffer)?;
        self.left -= length as u64;
        if length == 0 && self.left > 0 && !buffer.is_empty() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(length)
    }
}
