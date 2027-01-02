//! Where a repository is.

use std::fmt::{self, Display, Formatter};

use ureq::http::Uri;

use crate::index::INDEX;

const GITHUB: &str = "github.com";

/// What the player gave is not the address of a repository.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("it is not the address of a repository")]
pub struct WrongAddress;

/// The address of a repository, as the player reads it: without `https://`, the only way there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Address {
    /// A GitHub repository, by its owner and its name.
    GitHub(String, String),
    /// A folder on the web.
    Web(String),
}

impl Address {
    /// Reads what a player copies from a browser or types.
    pub fn parse(text: &str) -> Result<Self, WrongAddress> {
        let text = text.trim();
        let text = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
            Some(_) => return Err(WrongAddress),
            None => text,
        };
        if text.contains(['?', '#', '@', '\\', '%']) {
            return Err(WrongAddress);
        }
        let (host, path) = text.split_once('/').unwrap_or((text, ""));
        let host = host.to_ascii_lowercase();
        let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
        if parts.iter().any(|part| matches!(*part, "." | "..")) {
            return Err(WrongAddress);
        }
        if host == GITHUB || host == "www.github.com" {
            // The address of a page inside the repository will do.
            let [owner, name, ..] = parts[..] else {
                return Err(WrongAddress);
            };
            let name = name.strip_suffix(".git").unwrap_or(name);
            if !is_github_name(owner) || !is_github_name(name) {
                return Err(WrongAddress);
            }
            return Ok(Self::GitHub(owner.to_owned(), name.to_owned()));
        }
        let folder = match parts[..] {
            [ref folder @ .., INDEX] => folder,
            ref folder => folder,
        };
        let address = [&[host.as_str()], folder].concat().join("/");
        let is_address = host.contains('.')
            && format!("https://{address}/")
                .parse::<Uri>()
                .is_ok_and(|uri| uri.host().is_some_and(|host| !host.is_empty()));
        is_address.then_some(Self::Web(address)).ok_or(WrongAddress)
    }

    /// Whether both are the same repository. GitHub ignores the case of names.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::GitHub(..), Self::GitHub(..)) => {
                self.to_string().eq_ignore_ascii_case(&other.to_string())
            }
            _ => self == other,
        }
    }

    /// The page where the player makes a key that only reads, if this repository can be private.
    pub fn key_page(&self) -> Option<String> {
        match self {
            Self::GitHub(owner, _) => Some(format!(
                "https://{GITHUB}/settings/personal-access-tokens/new\
                 ?name=BathynomOS&target_name={owner}&expires_in=none&contents=read"
            )),
            Self::Web(_) => None,
        }
    }
}

impl Display for Address {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::GitHub(owner, name) => write!(f, "{GITHUB}/{owner}/{name}"),
            Self::Web(address) => f.write_str(address),
        }
    }
}

fn is_github_name(text: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
    !matches!(text, "" | "." | "..") && text.bytes().all(is_allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_as_players_copy_it() {
        for (text, address) in [
            ("github.com/someone/plugins", "github.com/someone/plugins"),
            (
                " https://GitHub.com/someone/plugins.git\n",
                "github.com/someone/plugins",
            ),
            (
                "https://www.github.com/someone/plugins/releases/tag/plugins",
                "github.com/someone/plugins",
            ),
            ("https://Example.org/", "example.org"),
            ("example.org/my/Plugins/", "example.org/my/Plugins"),
            (
                "https://example.org:8443/a/plugins.toml",
                "example.org:8443/a",
            ),
        ] {
            let read = Address::parse(text);
            assert_eq!(read.map(|it| it.to_string()).as_deref(), Ok(address));
        }
    }

    #[test]
    fn what_is_no_address_is_refused() {
        for text in [
            "",
            "plugins",
            "http://example.org",
            "file:///etc",
            "github.com",
            "github.com/someone",
            "github.com/some one/plugins",
            "github.com/someone/.git",
            "me@example.org/a",
            "example.org/a?b",
            "example.org/../a",
            "example.org/a b",
        ] {
            assert_eq!(Address::parse(text), Err(WrongAddress), "{text}");
        }
    }

    #[test]
    fn only_github_ignores_the_case_of_names() -> Result<(), WrongAddress> {
        for (one, other, is_same) in [
            (
                "github.com/Someone/Plugins",
                "github.com/someone/plugins",
                true,
            ),
            (
                "github.com/someone/plugins",
                "github.com/someone/other",
                false,
            ),
            ("example.org/A", "example.org/a", false),
        ] {
            let (one, other) = (Address::parse(one)?, Address::parse(other)?);
            assert_eq!(one.is_same(&other), is_same, "{one} {other}");
        }
        Ok(())
    }

    #[test]
    fn only_a_repository_that_can_be_private_has_a_page_for_keys() -> Result<(), WrongAddress> {
        let page = Address::parse("github.com/someone/plugins")?.key_page();
        assert!(page.is_some_and(|page| page.contains("target_name=someone&")));
        assert_eq!(Address::parse("example.org")?.key_page(), None);
        Ok(())
    }
}
