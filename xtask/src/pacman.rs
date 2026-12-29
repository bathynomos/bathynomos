//! What pacman's databases say of a package.

use std::collections::BTreeMap;

use anyhow::{Context, Result};

/// The files `desc` and `files` of a package, whose sections each start with a name such as
/// `%LICENSE%` and end with an empty line.
#[derive(Default)]
pub struct Entry<'a>(BTreeMap<&'a str, Vec<&'a str>>);

impl<'a> Entry<'a> {
    pub fn parse(text: &'a str) -> Self {
        let mut sections = BTreeMap::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            if let Some(name) = line
                .strip_prefix('%')
                .and_then(|name| name.strip_suffix('%'))
            {
                let values = lines.by_ref().take_while(|line| !line.is_empty());
                sections.insert(name, values.collect());
            }
        }
        Self(sections)
    }

    /// Every value of a section, none for one that the package does not have.
    pub fn values(&self, name: &str) -> &[&'a str] {
        self.0.get(name).map_or(&[], Vec::as_slice)
    }

    /// The value of a section that every package has.
    pub fn value(&self, name: &str) -> Result<&'a str> {
        self.values(name)
            .first()
            .copied()
            .with_context(|| format!("a package has no {name}"))
    }

    /// What it was built from. Older packages do not name it when it is themselves.
    pub fn base(&self) -> Result<&'a str> {
        self.value("BASE").or_else(|_| self.value("NAME"))
    }
}
