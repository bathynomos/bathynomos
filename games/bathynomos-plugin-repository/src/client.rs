//! Asking a repository for its list and its archives.

use std::io::{self, Read, Write};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::config::RedirectAuthHeaders;
use ureq::http::{Response, StatusCode};
use ureq::{Agent, Body};

use crate::address::Address;
use crate::index::{INDEX, INDEX_LIMIT, Index, IndexError, Listed};

/// The release of a GitHub repository that holds its plugins.
const RELEASE: &str = "plugins";

/// Most bytes of what GitHub says of a release.
const RELEASE_LIMIT: u64 = 8 << 20;

/// How long the site may stay silent. A large archive takes as long as it needs.
const SILENCE: Duration = Duration::from_secs(30);

const BLOCK: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The repository is private and the key, if any, does not open it, or there is none.
    #[error("there is no such repository, or it is private")]
    Closed,
    #[error("the repository does not accept this key")]
    Key,
    #[error("the repository has no plugin there")]
    Missing,
    /// It asks to be left alone for a while, or has a failure of its own.
    #[error("the repository is busy")]
    Busy,
    #[error("the repository cannot be reached: {0}")]
    Unreachable(#[source] ureq::Error),
    #[error("the list of plugins cannot be read: {0}")]
    Index(#[from] IndexError),
    #[error("the archive is not the one of the list")]
    Damaged,
    #[error("the archive cannot be written: {0}")]
    Write(#[source] io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Reads one repository. Each call waits for the answer.
pub struct Client {
    agent: Agent,
    address: Address,
    key: Option<String>,
    sites: Sites,
}

struct Sites {
    /// What comes before the address of a folder.
    scheme: &'static str,
    github: String,
    github_api: String,
}

impl Client {
    /// Fails for what cannot be a key. Only GitHub takes one.
    pub fn new(agent: Agent, address: Address, key: Option<&str>) -> Result<Self> {
        let sites = Sites {
            scheme: "https",
            github: "https://github.com".into(),
            github_api: "https://api.github.com".into(),
        };
        Self::at(sites, agent, address, key)
    }

    fn at(sites: Sites, agent: Agent, address: Address, key: Option<&str>) -> Result<Self> {
        let key = key.map(str::trim);
        if key.is_some_and(|key| key.is_empty() || !key.bytes().all(|it| it.is_ascii_graphic())) {
            return Err(Error::Key);
        }
        Ok(Self {
            agent,
            address,
            key: key.map(str::to_owned),
            sites,
        })
    }

    /// The list of its plugins.
    pub fn index(&self) -> Result<Index> {
        let text = read(self.file(INDEX)?, INDEX_LIMIT)?;
        let text = String::from_utf8(text)
            .map_err(|_| IndexError::Wrong("the list of plugins is not in UTF-8"))?;
        Ok(Index::read(&text)?)
    }

    /// Writes the archive of a plugin in `output`. What is there is only good once this returns without an error.
    pub fn fetch(&self, plugin: &Listed, output: &mut impl Write) -> Result<()> {
        let mut answer = self.file(&plugin.file)?;
        // One byte more tells an archive that is too long from the right one.
        let mut archive = answer.body_mut().as_reader().take(plugin.size + 1);
        let mut digest = Sha256::new();
        let mut size = 0;
        let mut block = vec![0; BLOCK];
        loop {
            let read = archive
                .read(&mut block)
                .map_err(|error| Error::Unreachable(error.into()))?;
            if read == 0 {
                break;
            }
            size += read as u64;
            digest.update(&block[..read]);
            output.write_all(&block[..read]).map_err(Error::Write)?;
        }
        output.flush().map_err(Error::Write)?;
        let digest: String = digest
            .finalize()
            .iter()
            .map(|it| format!("{it:02x}"))
            .collect();
        if size != plugin.size || digest != plugin.sha256 {
            return Err(Error::Damaged);
        }
        Ok(())
    }

    /// The answer that holds the file `name` of the repository.
    fn file(&self, name: &str) -> Result<Response<Body>> {
        let Sites { scheme, github, .. } = &self.sites;
        match (&self.address, &self.key) {
            (Address::Web(folder), _) => {
                self.ask(&format!("{scheme}://{folder}/{name}"), None, Error::Missing)
            }
            (Address::GitHub(owner, repository), None) => {
                let address =
                    format!("{github}/{owner}/{repository}/releases/download/{RELEASE}/{name}");
                self.ask(&address, None, Error::Closed)
            }
            (Address::GitHub(owner, repository), Some(key)) => {
                self.private_file(owner, repository, name, key)
            }
        }
    }

    /// GitHub gives the files of a private repository by their number only.
    fn private_file(
        &self,
        owner: &str,
        repository: &str,
        name: &str,
        key: &str,
    ) -> Result<Response<Body>> {
        #[derive(Deserialize)]
        struct Release {
            assets: Vec<Asset>,
        }
        #[derive(Deserialize)]
        struct Asset {
            id: u64,
            name: String,
        }
        let releases = format!(
            "{}/repos/{owner}/{repository}/releases",
            self.sites.github_api
        );
        let release = self.ask(
            &format!("{releases}/tags/{RELEASE}"),
            Some((key, "application/vnd.github+json")),
            Error::Closed,
        )?;
        let release: Release = serde_json::from_slice(&read(release, RELEASE_LIMIT)?)
            .map_err(|error| Error::Unreachable(ureq::Error::Json(error)))?;
        let asset = release.assets.iter().find(|asset| asset.name == name);
        let asset = asset.ok_or(Error::Missing)?.id;
        self.ask(
            &format!("{releases}/assets/{asset}"),
            Some((key, "application/octet-stream")),
            Error::Missing,
        )
    }

    /// `absent` is what it means when nothing is there. The key follows to the new name of a
    /// repository, and not to the other site that GitHub sends to for a file.
    fn ask(
        &self,
        address: &str,
        key_and_type: Option<(&str, &str)>,
        absent: Error,
    ) -> Result<Response<Body>> {
        let mut request = self.agent.get(address);
        if let Some((key, kind)) = key_and_type {
            request = request
                .header("Authorization", format!("Bearer {key}"))
                .header("Accept", kind)
                .header("X-GitHub-Api-Version", "2022-11-28");
        }
        let request = request
            .config()
            .https_only(self.sites.scheme == "https")
            .http_status_as_error(false)
            .redirect_auth_headers(RedirectAuthHeaders::SameHost)
            .timeout_global(None)
            .timeout_connect(Some(SILENCE))
            .timeout_recv_response(Some(SILENCE))
            .timeout_per_read(Some(SILENCE))
            .build();
        let answer = request.call().map_err(Error::Unreachable)?;
        match answer.status() {
            StatusCode::OK => Ok(answer),
            StatusCode::NOT_FOUND | StatusCode::GONE => Err(absent),
            StatusCode::UNAUTHORIZED if key_and_type.is_none() => Err(absent),
            StatusCode::UNAUTHORIZED => Err(Error::Key),
            StatusCode::FORBIDDEN if key_and_type.is_some() && !is_limit(&answer) => {
                Err(Error::Key)
            }
            _ => Err(Error::Busy),
        }
    }
}

/// Whether GitHub refuses because it was asked too much, and not because of the key.
fn is_limit(answer: &Response<Body>) -> bool {
    let headers = answer.headers();
    headers.contains_key("retry-after")
        || headers
            .get("x-ratelimit-remaining")
            .is_some_and(|left| left == "0")
}

fn read(mut answer: Response<Body>, limit: u64) -> Result<Vec<u8>> {
    let body = answer.body_mut().with_config().limit(limit);
    body.read_to_vec().map_err(Error::Unreachable)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// A site that gives these answers, one for each request, and tells the requests. An answer
    /// is a status, headers and a body.
    fn site(answers: Vec<(u16, &str, &[u8])>) -> io::Result<(String, Receiver<String>)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let host = listener.local_addr()?.to_string();
        let (heard, requests) = mpsc::channel();
        let answers: Vec<_> = answers
            .into_iter()
            .map(|(status, headers, body)| {
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status} -\r\n{headers}Content-Length: {length}\r\n\
                     Connection: close\r\n\r\n"
                );
                [head.replace("{host}", &host).as_bytes(), body].concat()
            })
            .collect();
        thread::spawn(move || {
            for answer in answers {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let _ = heard.send(head_of(&stream));
                let _ = stream.write_all(&answer);
            }
        });
        Ok((host, requests))
    }

    fn head_of(stream: &TcpStream) -> String {
        let lines = BufReader::new(stream)
            .lines()
            .map_while(std::result::Result::ok);
        let head: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
        head.join("\n").to_lowercase()
    }

    /// Without the proxy that the environment of a test may name.
    fn client(host: &str, address: Address, key: Option<&str>) -> Result<Client> {
        let agent = Agent::config_builder().proxy(None).build().into();
        let sites = Sites {
            scheme: "http",
            github: format!("http://{host}"),
            github_api: format!("http://{host}/api"),
        };
        Client::at(sites, agent, address, key)
    }

    fn github() -> Address {
        Address::GitHub("someone".into(), "mine".into())
    }

    const LIST: &[u8] = b"format = 1\nname = \"Mine\"\n";

    fn zip() -> Listed {
        Listed {
            id: "zip".into(),
            name: "Zip".into(),
            version: "1".into(),
            runs: true,
            file: "zip.bathynomos-plugin".into(),
            size: 3,
            // Of "abc".
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        }
    }

    #[test]
    fn a_folder_on_the_web_gives_its_list_and_the_archive_of_the_list() -> TestResult {
        let (host, requests) = site(vec![
            (200, "", LIST),
            (200, "", b"abc"),
            (200, "", b"abd"),
            (200, "", b"abcd"),
            (404, "", b""),
            (401, "", b""),
        ])?;
        let client = client(&host, Address::Web(format!("{host}/a")), None)?;
        assert_eq!(client.index()?.name, "Mine");
        let mut archive = Vec::new();
        client.fetch(&zip(), &mut archive)?;
        assert_eq!(archive, b"abc");
        for _ in 0..2 {
            let other = client.fetch(&zip(), &mut Vec::new());
            assert!(matches!(other, Err(Error::Damaged)));
        }
        for _ in 0..2 {
            assert!(matches!(client.index(), Err(Error::Missing)));
        }
        assert!(requests.recv()?.starts_with("get /a/plugins.toml "));
        assert!(
            requests
                .recv()?
                .starts_with("get /a/zip.bathynomos-plugin ")
        );
        Ok(())
    }

    #[test]
    fn a_public_repository_needs_no_key_and_a_private_one_looks_absent() -> TestResult {
        let (host, requests) = site(vec![(200, "", LIST), (404, "", b"")])?;
        let client = client(&host, github(), None)?;
        assert_eq!(client.index()?.name, "Mine");
        assert!(matches!(client.index(), Err(Error::Closed)));
        let asked = requests.recv()?;
        assert!(asked.starts_with("get /someone/mine/releases/download/plugins/plugins.toml "));
        Ok(())
    }

    #[test]
    fn a_private_file_comes_with_the_key_which_goes_to_no_other_site() -> TestResult {
        let release = br#"{"assets":[{"id":4,"name":"other"},{"id":7,"name":"plugins.toml"}]}"#;
        let (storage, stored) = site(vec![(200, "", LIST)])?;
        // By a name that is not the one of the first site.
        let storage = storage.replace("127.0.0.1", "localhost");
        let stored_there = format!("Location: http://{storage}/stored\r\n");
        let (host, requests) = site(vec![
            (301, "Location: http://{host}/renamed\r\n", b""),
            (200, "", release),
            (302, &stored_there, b""),
        ])?;
        let client = client(&host, github(), Some(" Secret\n"))?;
        assert_eq!(client.index()?.name, "Mine");
        let (release, renamed, asset) = (requests.recv()?, requests.recv()?, requests.recv()?);
        assert!(release.starts_with("get /api/repos/someone/mine/releases/tags/plugins "));
        assert!(renamed.starts_with("get /renamed "));
        assert!(asset.starts_with("get /api/repos/someone/mine/releases/assets/7 "));
        assert!(asset.contains("accept: application/octet-stream"));
        for request in [release, renamed, asset] {
            assert!(request.contains("authorization: bearer secret"));
        }
        let stored = stored.recv()?;
        assert!(stored.starts_with("get /stored "));
        assert!(!stored.contains("secret"));
        Ok(())
    }

    #[test]
    fn a_key_that_is_refused_is_told_from_a_site_that_is_busy() -> TestResult {
        let (host, _requests) = site(vec![
            (401, "", b""),
            (403, "X-RateLimit-Remaining: 58\r\n", b""),
            (403, "X-RateLimit-Remaining: 0\r\n", b""),
            (404, "", b""),
            (503, "", b""),
        ])?;
        let client = client(&host, github(), Some("key"))?;
        assert!(matches!(client.index(), Err(Error::Key)));
        assert!(matches!(client.index(), Err(Error::Key)));
        assert!(matches!(client.index(), Err(Error::Busy)));
        assert!(matches!(client.index(), Err(Error::Closed)));
        assert!(matches!(client.index(), Err(Error::Busy)));
        Ok(())
    }

    #[test]
    fn what_cannot_be_a_key_is_refused() {
        for key in ["", "two words", "clé"] {
            let refused = client("localhost", github(), Some(key)).err();
            assert!(matches!(refused, Some(Error::Key)), "{key}");
        }
    }
}
