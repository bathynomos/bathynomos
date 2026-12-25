//! What `hearth-web` is asked, and what it makes of each page that shows (`protocols/web.md`).

use std::fmt;

use serde::{Deserialize, Serialize};
use url::Url;

/// The page to show, and how it ends.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Request {
    pub page: Url,
    /// The hosts that a page comes from, each with those under it.
    pub hosts: Vec<String>,
    /// The page that ends it, without its query.
    pub answer_page: Url,
    pub answer: Answer,
    /// The code of the language that the player reads, such as `fr`.
    pub language: String,
}

/// Where the last page has its answer.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    /// In a parameter of its address.
    Parameter(String),
    /// In a member of the JSON object that it is.
    Member(String),
}

/// What the program says once, before it ends.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Answer(String),
    Failed(Failure),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Failure {
    /// The first page cannot be reached.
    Unreachable,
    /// The last page has no answer, or what shows the pages stopped.
    Unexpected,
}

/// What to do with a page that is about to show.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Judgement {
    Shows,
    /// It is not from one of the hosts.
    Stays,
    /// It is the last one.
    Ends(Outcome),
    /// It is the last one, and its content has the answer.
    HasAnswer,
}

impl Request {
    /// What to do with the page at `address`.
    pub fn judge(&self, address: &str) -> Judgement {
        let Ok(address) = Url::parse(address) else {
            return Judgement::Stays;
        };
        if !self.is_among_hosts(&address) {
            return Judgement::Stays;
        }
        let is_last = address.origin() == self.answer_page.origin()
            && address.path() == self.answer_page.path();
        match &self.answer {
            _ if !is_last => Judgement::Shows,
            Answer::Member(_) => Judgement::HasAnswer,
            Answer::Parameter(name) => {
                let mut parameters = address.query_pairs();
                let value = parameters.find(|(parameter, _)| parameter == name);
                Judgement::Ends(Outcome::of(value.map(|(_, value)| value.into_owned())))
            }
        }
    }

    /// What the last page answers, from its `content`.
    pub fn read(&self, content: &[u8]) -> Outcome {
        let Answer::Member(name) = &self.answer else {
            return Outcome::of(None);
        };
        let mut content: serde_json::Value = serde_json::from_slice(content).unwrap_or_default();
        Outcome::of(match content.get_mut(name).map(serde_json::Value::take) {
            Some(serde_json::Value::String(answer)) => Some(answer),
            _ => None,
        })
    }

    fn is_among_hosts(&self, address: &Url) -> bool {
        let host = address.host_str().unwrap_or_default();
        address.scheme() == "https"
            && address.port().is_none()
            && self.hosts.iter().any(|of| {
                host.strip_suffix(of.as_str())
                    .is_some_and(|under| under.is_empty() || under.ends_with('.'))
            })
    }
}

impl Outcome {
    fn of(answer: Option<String>) -> Self {
        match answer {
            Some(answer) if !answer.is_empty() => Self::Answer(answer),
            _ => Self::Failed(Failure::Unexpected),
        }
    }
}

/// The answer signs in: it stays out of what is printed.
impl fmt::Debug for Outcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answer(_) => formatter.write_str("Answer(..)"),
            Self::Failed(failure) => formatter.debug_tuple("Failed").field(failure).finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), url::ParseError>;

    fn request(answer: Answer) -> Result<Request, url::ParseError> {
        Ok(Request {
            page: Url::parse("https://accounts.example.org/sign-in")?,
            hosts: vec!["example.org".to_owned()],
            answer_page: Url::parse("https://example.org/signed-in")?,
            answer,
            language: "fr".to_owned(),
        })
    }

    #[test]
    fn a_page_shows_only_from_the_hosts() -> TestResult {
        let request = request(Answer::Parameter("code".to_owned()))?;
        for (address, judgement) in [
            (
                "https://accounts.example.org/sign-in?next=1",
                Judgement::Shows,
            ),
            ("https://example.org/", Judgement::Shows),
            ("https://EXAMPLE.org/", Judgement::Shows),
            ("http://example.org/", Judgement::Stays),
            ("https://badexample.org/", Judgement::Stays),
            ("https://example.org.example.net/", Judgement::Stays),
            ("https://example.org@example.net/", Judgement::Stays),
            ("https://example.org:8443/", Judgement::Stays),
            ("about:blank", Judgement::Stays),
            ("", Judgement::Stays),
        ] {
            assert_eq!(request.judge(address), judgement, "{address}");
        }
        Ok(())
    }

    #[test]
    fn the_address_of_the_last_page_has_the_answer() -> TestResult {
        let request = request(Answer::Parameter("code".to_owned()))?;
        for (address, answer) in [
            (
                "https://example.org/signed-in?from=a&code=a%2Bb+c#top",
                Some("a+b c"),
            ),
            ("https://example.org/signed-in?error=refused", None),
            ("https://example.org/signed-in?code=", None),
        ] {
            let outcome = Outcome::of(answer.map(str::to_owned));
            assert_eq!(
                request.judge(address),
                Judgement::Ends(outcome),
                "{address}"
            );
        }
        for address in [
            "https://example.org/signed-in/again?code=a",
            "https://accounts.example.org/signed-in?code=a",
        ] {
            assert_eq!(request.judge(address), Judgement::Shows, "{address}");
        }
        Ok(())
    }

    #[test]
    fn the_content_of_the_last_page_has_the_answer() -> TestResult {
        let request = request(Answer::Member("code".to_owned()))?;
        let last = request.judge("https://example.org/signed-in?client=store");
        assert_eq!(last, Judgement::HasAnswer);
        let answer = request.read(br#"{"code": "abc", "other": 1}"#);
        assert_eq!(answer, Outcome::Answer("abc".to_owned()));
        for content in [r#"{"code": null}"#, r#"{"code": 1}"#, "[]", "<html>", ""] {
            let outcome = request.read(content.as_bytes());
            assert_eq!(outcome, Outcome::Failed(Failure::Unexpected), "{content}");
        }
        Ok(())
    }

    #[test]
    fn an_answer_is_not_printed() {
        assert_eq!(
            format!("{:?}", Outcome::Answer("abc".to_owned())),
            "Answer(..)"
        );
    }
}
