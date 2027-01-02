//! Receives a channel from where a list says that it is, as a flow of MPEG-TS.

mod rtsp;

use std::io::{self, Read};

use bathynomos_kit::http;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the channel does not come: {0}")]
    Silent(#[from] io::Error),
    #[error("the channel is refused: {0}")]
    Refused(u16),
    #[error("the channel is not sent in a way that is understood")]
    Unknown,
    #[error(transparent)]
    Server(#[from] http::Error),
}

/// What a channel sends from now on. It waits for the first bytes, and fails later if
/// nothing comes any more.
pub type Flow = Box<dyn Read + Send>;

/// Receives the channel from the first of these addresses where it comes.
pub fn open(locations: &[String]) -> Result<Flow, Error> {
    let mut failure = Error::Unknown;
    for location in locations {
        match open_one(location) {
            Ok(flow) => return Ok(flow),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

fn open_one(location: &str) -> Result<Flow, Error> {
    match location.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("rtsp") => {
            Ok(Box::new(rtsp::open(rest)?))
        }
        _ => fetch(location),
    }
}

fn fetch(location: &str) -> Result<Flow, Error> {
    // It has no end, so only its beginning is waited for.
    let agent = http::config()
        .timeout_global(None)
        .timeout_recv_response(Some(http::ANSWER_WITHIN))
        .build()
        .new_agent();
    let answer = agent.get(location).call().map_err(http::Error::from)?;
    Ok(Box::new(answer.into_body().into_reader()))
}
