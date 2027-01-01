//! The devices of the home, as the library keeps them on this console
//! (docs/adr/0070-one-home-of-paired-devices.md).

use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result};
use serde_json::Value;

const FILE: &str = "/var/lib/bathynomos/home/device.json";

/// The place of the device called `name` on the page of the devices of this console, itself
/// called `own`. None while the console does not know both names.
pub fn place_of(name: &str, own: &str) -> Result<Option<usize>> {
    let names = names(&read()?)?;
    if !names.values().any(|known| known.eq_ignore_ascii_case(own)) {
        return Ok(None);
    }
    let mut others = names
        .values()
        .filter(|known| !known.eq_ignore_ascii_case(own));
    Ok(others.position(|other| other.eq_ignore_ascii_case(name)))
}

/// Whether this console knows that a device was taken out of the home.
pub fn has_a_removal() -> Result<bool> {
    let list = read()?;
    let removals = list["removals"].as_array();
    Ok(!removals.context("the list has no removals")?.is_empty())
}

fn read() -> Result<Value> {
    let file = fs::read_to_string(FILE).with_context(|| format!("reading {FILE}"))?;
    let mut file: Value = serde_json::from_str(&file).with_context(|| format!("parsing {FILE}"))?;
    Ok(file["list"].take())
}

/// The last name of each device by its key, in the order of the page.
fn names(list: &Value) -> Result<BTreeMap<String, String>> {
    let mut last: BTreeMap<String, (u64, String)> = BTreeMap::new();
    for entry in list["entries"]
        .as_array()
        .context("the list has no entries")?
    {
        let body = entry["body"].as_str().context("an entry has no body")?;
        let device: Value = serde_json::from_str(body).context("parsing an entry")?;
        let text = |name: &str| {
            let text = device[name].as_str().map(ToOwned::to_owned);
            text.with_context(|| format!("an entry has no {name}"))
        };
        let version = device["version"].as_u64();
        let written = (version.context("an entry has no version")?, text("name")?);
        let known = last.entry(text("key")?).or_default();
        if *known < written {
            *known = written;
        }
    }
    let names = last.into_iter().map(|(key, (_, name))| (key, name));
    Ok(names.collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_device_has_the_name_of_its_last_entry() -> Result<()> {
        let entry = |key: &str, name: &str, version: u32| {
            let body = json!({ "key": key, "name": name, "version": version });
            json!({ "by": "a", "body": body.to_string(), "signature": "" })
        };
        let list = json!({ "entries": [
            entry("b", "Attic", 1),
            entry("a", "Ada", 12),
            entry("a", "BathynomOS", 2),
        ]});
        let names = names(&list)?;
        assert!(names.values().eq(["Ada", "Attic"]));
        Ok(())
    }
}
