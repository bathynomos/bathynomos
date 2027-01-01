//! Conversations with a server that answers as the service does. Its lists are made up.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use bathynomos_achievements::talk::{Achievement, Unlock};

use super::*;

type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

const DIGEST: &str = "900150983cd24fb0d6963f7d28e17f72";

/// What answers a request, given its path and its body: a status and a body.
type Handler = fn(&str, &str) -> (u16, Vec<u8>);

struct Server {
    address: String,
    /// The first line, the user agent and the body of each request.
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(handler: Handler) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}", listener.local_addr()?);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // A client that leaves is the test's to notice.
                let _ = answer(&stream, handler, &kept);
            }
        });
        Ok(Self { address, requests })
    }

    fn requests(&self) -> Vec<String> {
        locked(&self.requests).clone()
    }

    /// The answers to a task, the end apart.
    fn hold(&self, task: &Task, directory: &Path) -> io::Result<(Vec<Answer>, Option<End>)> {
        let conversation = Conversation {
            service: Service::at(&self.address).ok_or(io::ErrorKind::InvalidInput)?,
            curl: Curl::without_encryption("BathynomOS/1"),
            directory,
        };
        let mut answers = Vec::new();
        conversation.hold(task, |answer| {
            answers.push(answer);
            Ok(())
        })?;
        let end = match answers.pop() {
            Some(Answer::End(end)) => Some(end),
            _ => None,
        };
        Ok((answers, end))
    }
}

fn locked(requests: &Mutex<Vec<String>>) -> MutexGuard<'_, Vec<String>> {
    requests.lock().unwrap_or_else(PoisonError::into_inner)
}

fn answer(
    mut stream: &TcpStream,
    handler: Handler,
    requests: &Mutex<Vec<String>>,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let (mut length, mut agent) = (0, String::new());
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.trim_end().split_once(": ") else {
            break;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap_or(0),
            "user-agent" => value.clone_into(&mut agent),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).into_owned();
    let path = first.split(' ').nth(1).unwrap_or_default();
    let (status, answer) = handler(path, &body);
    locked(requests).push(format!("{path} {agent} {body}"));
    write!(
        stream,
        "HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        answer.len()
    )?;
    stream.write_all(&answer)
}

fn token() -> Account {
    Account::Token {
        user: "Ada".to_owned(),
        token: "secret".to_owned(),
    }
}

fn task(account: Account) -> Task {
    Task {
        account,
        unlocks: Vec::new(),
        games: Vec::new(),
        pictures: Vec::new(),
    }
}

fn unlock(achievement: u32, at: u64) -> Unlock {
    Unlock {
        achievement,
        game: DIGEST.to_owned(),
        at,
    }
}

/// The value of a field of a form.
fn field<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    body.split('&')
        .find_map(|field| field.strip_prefix(name)?.strip_prefix('='))
}

fn refused(status: u16, code: &str) -> (u16, Vec<u8>) {
    let body = format!(r#"{{"Success":false,"Status":{status},"Code":"{code}","Error":"No."}}"#);
    (status, body.into())
}

/// An account, a game of two sets, and two pictures.
fn service(path: &str, body: &str) -> (u16, Vec<u8>) {
    let achievement = |id: u32| {
        format!(
            r#"{{"ID":{id},"Title":"Title {id}","Description":"Description {id}","Flags":3,
                "Points":5,"MemAddr":"0xH0010={id}","Author":"A","BadgeName":"p{id}",
                "Created":1,"Modified":1}}"#
        )
    };
    let set = |game: u32, id: u32| {
        format!(
            r#"{{"AchievementSetId":{game},"GameId":{game},"Title":"S","Type":"core",
                "ImageIconUrl":"https://a/i.png","Achievements":[{}],"Leaderboards":[]}}"#,
            achievement(id)
        )
    };
    match path {
        "/Badge/p1.png" => return (200, PNG.to_vec()),
        "/Badge/page.png" => return (200, b"<html>".to_vec()),
        "/dorequest.php" => {}
        _ => return (404, b"<html>".to_vec()),
    }
    let answer = match field(body, "r") {
        Some("login2") if field(body, "p") == Some("a+password") => {
            r#"{"Success":true,"User":"Ada","Token":"secret","Score":0,"SoftcoreScore":0,
                "Messages":0,"AvatarUrl":"https://a/a.png"}"#
                .to_owned()
        }
        _ if field(body, "t") != Some("secret") => return refused(401, "invalid_credentials"),
        Some("achievementsets") if field(body, "m") == Some(DIGEST) => format!(
            r#"{{"Success":true,"GameId":5,"Title":"G","ConsoleId":7,
                "ImageIconUrl":"https://a/i.png","Sets":[{},{}]}}"#,
            set(5, 1),
            set(6, 2)
        ),
        Some("unlocks") => {
            let unlocked = if field(body, "g") == Some("6") {
                "2"
            } else {
                ""
            };
            format!(r#"{{"Success":true,"UserUnlocks":[{unlocked}]}}"#)
        }
        Some("awardachievement") => match field(body, "a") {
            Some("1") => r#"{"Success":true,"AchievementID":1}"#.to_owned(),
            Some("2") => r#"{"Success":false,"AchievementID":2,
                    "Error":"User already has this achievement unlocked."}"#
                .to_owned(),
            _ => return refused(404, "not_found"),
        },
        _ => return refused(404, "not_found"),
    };
    (200, answer.into())
}

#[test]
fn a_password_opens_an_account_whose_games_are_then_given() -> TestResult {
    let server = Server::start(service)?;
    let directory = tempfile::tempdir()?;
    let task = Task {
        games: vec![DIGEST.to_owned(), "unknown".to_owned()],
        ..task(Account::Password {
            user: "ada".to_owned(),
            password: "a password".to_owned(),
        })
    };
    let (answers, end) = server.hold(&task, directory.path())?;
    let achievement = |id: u32| Achievement {
        id,
        title: format!("Title {id}"),
        description: format!("Description {id}"),
        condition: format!("0xH0010={id}"),
        picture: format!("p{id}"),
        toward: None,
    };
    assert_eq!(
        answers,
        [
            Answer::SignedIn(SignedIn {
                user: "Ada".to_owned(),
                name: "Ada".to_owned(),
                token: "secret".to_owned(),
            }),
            Answer::Game(Game {
                digest: DIGEST.to_owned(),
                achievements: vec![achievement(1), achievement(2)],
                unlocked: vec![2],
            }),
            Answer::Game(Game {
                digest: "unknown".to_owned(),
                achievements: vec![],
                unlocked: vec![],
            }),
        ]
    );
    assert_eq!(end, Some(End::Done));
    let requests = server.requests();
    assert!(
        requests
            .iter()
            .all(|request| request.starts_with("/dorequest.php BathynomOS/1 ")),
        "{requests:?}"
    );
    Ok(())
}

#[test]
fn unlocks_are_sent_with_their_age_of_two_weeks_at_most() -> TestResult {
    let server = Server::start(service)?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs();
    let task = Task {
        // The last one by a clock that was ahead.
        unlocks: vec![
            unlock(1, 0),
            unlock(2, now - 100),
            unlock(404, now - 100),
            unlock(1, now + 5_000),
        ],
        ..task(token())
    };
    let (answers, end) = server.hold(&task, Path::new("/nowhere"))?;
    let sent = |achievement, accepted| Answer::Sent {
        achievement,
        accepted,
    };
    assert_eq!(
        answers,
        [
            sent(1, true),
            sent(2, true),
            sent(404, false),
            sent(1, true)
        ]
    );
    assert_eq!(end, Some(End::Done));
    let requests = server.requests();
    let ages: Vec<Option<u64>> = requests
        .iter()
        .map(|request| field(request, "o").and_then(|age| age.parse().ok()))
        .collect();
    assert_eq!(ages[0], Some(1_209_600));
    assert!(matches!(ages[1], Some(100..=160)), "{ages:?}");
    assert_eq!(ages[3], None);
    assert!(requests.iter().all(|request| request.contains("&h=0&")));
    Ok(())
}

#[test]
fn pictures_are_written_whole_and_one_that_is_missing_stops_nothing() -> TestResult {
    let server = Server::start(service)?;
    let directory = tempfile::tempdir()?;
    let task = Task {
        pictures: ["missing", "page", "../p1", "a b", "p1"]
            .map(str::to_owned)
            .into(),
        ..task(token())
    };
    let (answers, end) = server.hold(&task, directory.path())?;
    assert_eq!(answers, [Answer::Picture("p1".to_owned())]);
    assert_eq!(end, Some(End::Done));
    let files: Vec<_> = fs::read_dir(directory.path())?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<io::Result<_>>()?;
    assert_eq!(files, ["p1.png"]);
    assert_eq!(fs::read(directory.path().join("p1.png"))?, PNG);
    Ok(())
}

#[test]
fn a_conversation_stops_at_the_first_thing_that_is_not_answered() -> TestResult {
    for (handler, expected) in [
        (
            (|_, _| refused(401, "expired_token")) as Handler,
            End::Refused,
        ),
        (|_, _| refused(403, "access_denied"), End::Unconfirmed),
        (|_, _| refused(403, "unsupported_client"), End::Outdated),
        (|_, _| refused(500, "internal_error"), End::Busy),
        (|_, _| (429, Vec::new()), End::Busy),
        (|_, _| (403, b"<html>".to_vec()), End::Busy),
        (|_, _| (503, b"<html>".to_vec()), End::Busy),
        (|_, _| (404, b"<html>".to_vec()), End::Unreachable),
        (|_, _| (302, Vec::new()), End::Unreachable),
        (|_, _| (200, b"<html>".to_vec()), End::Unreachable),
        (|_, _| (200, Vec::new()), End::Unreachable),
        (|_, _| (200, b"{}".to_vec()), End::Unreachable),
        (
            |_, _| (200, vec![b' '; ANSWER_LIMIT as usize + 1]),
            End::Unreachable,
        ),
    ] {
        let server = Server::start(handler)?;
        for task in [
            Task {
                unlocks: vec![unlock(1, 0), unlock(2, 0)],
                ..task(token())
            },
            Task {
                games: vec![DIGEST.to_owned(), DIGEST.to_owned()],
                ..task(token())
            },
            task(Account::Password {
                user: "Ada".to_owned(),
                password: "secret".to_owned(),
            }),
        ] {
            let (answers, end) = server.hold(&task, Path::new("/nowhere"))?;
            assert!(answers.is_empty(), "{answers:?}");
            assert_eq!(end, Some(expected));
        }
        assert_eq!(server.requests().len(), 3);
    }
    Ok(())
}

#[test]
fn no_server_is_one_that_cannot_be_reached() -> TestResult {
    let server = Server {
        // A port that is given to nobody.
        address: "http://127.0.0.1:1".to_owned(),
        requests: Arc::default(),
    };
    let task = Task {
        unlocks: vec![unlock(1, 0)],
        ..task(token())
    };
    let (answers, end) = server.hold(&task, Path::new("/nowhere"))?;
    assert!(answers.is_empty());
    assert_eq!(end, Some(End::Unreachable));
    Ok(())
}

#[test]
fn the_real_service_is_only_reached_with_encryption() -> TestResult {
    let server = Server::start(service)?;
    let request = Request {
        url: format!("{}/Badge/p1.png", server.address),
        body: None,
    };
    assert!(Curl::new("a".to_owned()).send(&request, 100)?.is_none());
    assert!(server.requests().is_empty());
    Ok(())
}
