use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::{ServerConfig, ServerConnection};

use super::*;

type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

/// A site that gives these answers, one for each request, and tells the requests.
fn site(answers: Vec<(u16, String)>) -> std::io::Result<(String, Receiver<String>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}", listener.local_addr()?);
    let (heard, requests) = mpsc::channel();
    thread::spawn(move || {
        for (status, body) in answers {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let head: Vec<String> = BufReader::new(&stream)
                .lines()
                .map_while(std::result::Result::ok)
                .take_while(|line| !line.is_empty())
                .collect();
            let _ = heard.send(head.join("\n"));
            let _ = write!(
                stream,
                "HTTP/1.1 {status} -\r\nLocation: /other\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Ok((address, requests))
}

/// Without the proxy that the environment of a test may name.
fn client(service: &str) -> Result<Client> {
    let agent = Agent::config_builder().proxy(None).build().into();
    Client::at(service, agent, " secret\n")
}

fn covers(count: usize, name: &str) -> String {
    let cover = |place| {
        format!(
            r#"{{"id":{place},"url":"{name}{place}","thumb":"small{place}","author":{{"name":"{name}"}}}}"#
        )
    };
    let covers: Vec<_> = (0..count).map(cover).collect();
    format!(r#"{{"success":true,"data":[{}]}}"#, covers.join(","))
}

#[test]
fn a_game_is_searched_by_its_title() -> TestResult {
    let body = r#"{"success":true,"data":[
        {"id":7,"name":"Night: Orchard","release_date":1009843200,"types":["steam"],"verified":true},
        {"id":8,"name":"Night Orchard II"}]}"#;
    let (service, requests) = site(vec![(200, body.to_owned())])?;
    let games = client(&service)?.search(" Night: Orchard/é.. ")?;
    let found: Vec<_> = (games.iter())
        .map(|game| (game.id, game.title.as_str(), game.year))
        .collect();
    assert_eq!(
        found,
        [
            (7, "Night: Orchard", Some(2002)),
            (8, "Night Orchard II", None)
        ]
    );
    let request = requests.recv()?;
    assert!(
        request.starts_with("GET /search/autocomplete/Night%3A%20Orchard%2F%C3%A9%2E%2E HTTP"),
        "{request}"
    );
    assert!(
        request
            .to_lowercase()
            .contains("authorization: bearer secret")
    );
    Ok(())
}

#[test]
fn square_covers_come_first_and_enough_of_them_end_the_search() -> TestResult {
    let (service, requests) = site(vec![
        (200, covers(2, "square")),
        (200, covers(50, "upright")),
    ])?;
    let found = client(&service)?.covers(7)?;
    assert_eq!(found.len(), MOST_COVERS);
    assert_eq!(found[1].picture, "square1");
    assert_eq!(found[1].preview, "small1");
    assert_eq!(found[2].author.as_deref(), Some("upright"));
    for shape in &SHAPES[..2] {
        let request = requests.recv()?;
        assert!(request.contains(shape), "{request}");
        for filter in ["types=static", "nsfw=false", "humor=false"] {
            assert!(request.contains(filter), "{request}");
        }
    }
    Ok(())
}

#[test]
fn what_the_site_refuses_is_told_apart() -> TestResult {
    for (status, expected) in [
        (401, "Key"),
        (429, "Busy"),
        (503, "Busy"),
        (200, "Unreachable"),
    ] {
        let (service, _requests) = site(vec![(status, "no".to_owned())])?;
        let Err(error) = client(&service)?.search("Night Orchard") else {
            return Err(format!("{status} passes for an answer").into());
        };
        assert!(format!("{error:?}").starts_with(expected), "{error:?}");
    }
    let (service, _requests) = site(vec![(404, String::new())])?;
    assert_eq!(client(&service)?.search("Night Orchard")?, []);
    for key in ["", " ", "a b", "a\nb", "é"] {
        let made = Client::new(agent("test", Duration::from_secs(1)), key);
        assert!(matches!(made, Err(Error::Key)), "{key:?}");
    }
    Ok(())
}

#[test]
fn a_picture_comes_from_the_site_alone_and_without_the_key() -> TestResult {
    let (service, requests) = site(vec![(200, "bytes".to_owned()), (302, String::new())])?;
    let client = client(&service)?;
    let address = format!("{service}/grid/a.png");
    assert_eq!(client.picture(&address)?, b"bytes");
    assert!(!requests.recv()?.contains("secret"));
    assert!(matches!(client.picture(&address), Err(Error::Missing)));
    for address in [
        "http://cdn2.steamgriddb.com/a.png",
        "https://steamgriddb.com.example.org/a.png",
        "https://evilsteamgriddb.com/a.png",
        "https://steamgriddb.com@192.168.1.1/a.png",
        "file:///etc/passwd",
        "/a.png",
        "",
    ] {
        let refused = client.picture(address);
        assert!(matches!(refused, Err(Error::ElsewherePicture)), "{address}");
    }
    assert!(client.is_of_the_site("https://cdn2.steamgriddb.com/grid/a.png"));
    Ok(())
}

#[test]
fn a_certificate_that_nobody_signed_is_not_trusted() -> TestResult {
    let own = rcgen::generate_simple_self_signed(["localhost".to_owned()])?;
    let key = PrivatePkcs8KeyDer::from(own.signing_key.serialize_der());
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![own.cert.der().clone()], key.into())?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("https://localhost:{}", listener.local_addr()?.port());
    thread::spawn(move || -> std::result::Result<(), Box<rustls::Error>> {
        let config = Arc::new(config);
        for mut stream in listener.incoming().flatten() {
            // It fails, as the client leaves.
            let _ = ServerConnection::new(Arc::clone(&config))?.complete_io(&mut stream);
        }
        Ok(())
    });
    let client = Client::at(&address, agent("test", Duration::from_secs(10)), "secret")?;
    let Err(Error::Unreachable(ureq::Error::Io(error))) = client.search("Quest") else {
        panic!("the site was not refused");
    };
    let refusal = error.get_ref().and_then(|error| error.downcast_ref());
    assert!(matches!(
        refusal,
        Some(rustls::Error::InvalidCertificate(_))
    ));
    Ok(())
}
