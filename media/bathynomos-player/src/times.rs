//! The times that the program tells, which a film or a song can make absurd: one that nothing
//! lasts is refused with its message.

use std::time::Duration;

use serde::de::Error;
use serde::{Deserialize, Deserializer};

/// Longer than anything is, in seconds: a month.
const LONGEST: f64 = 31.0 * 24.0 * 3600.0;

/// In seconds.
pub fn seconds<'de, D: Deserializer<'de>>(from: D) -> Result<f64, D::Error> {
    let told = f64::deserialize(from)?;
    // libmpv starts some films a little before their beginning.
    check(told.abs(), told)
}

pub fn all_seconds<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<f64>, D::Error> {
    let told = Vec::<f64>::deserialize(from)?;
    told.into_iter().map(|it| check(it.abs(), it)).collect()
}

pub fn duration<'de, D: Deserializer<'de>>(from: D) -> Result<Duration, D::Error> {
    let told = Duration::deserialize(from)?;
    check(told.as_secs_f64(), told)
}

fn check<T, E: Error>(seconds: f64, told: T) -> Result<T, E> {
    if is_likely(seconds) {
        Ok(told)
    } else {
        Err(E::custom("nothing lasts so long"))
    }
}

/// Whether a film or a song may last this many seconds.
pub fn is_likely(seconds: f64) -> bool {
    (0.0..=LONGEST).contains(&seconds)
}

#[cfg(test)]
mod tests {
    use crate::film;
    use crate::playback::{Mark, Report};

    #[test]
    fn what_nothing_lasts_is_refused() {
        let is_read = |told: &str| serde_json::from_str::<film::Report>(told).is_ok();
        assert!(is_read(r#"{"Lasts":7200.0}"#) && is_read(r#"{"Reached":-0.04}"#));
        for told in [
            r#"{"Lasts":1e12}"#,
            r#"{"Lasts":-1e12}"#,
            r#"{"Reached":1e12}"#,
        ] {
            assert!(!is_read(told), "{told}");
        }
        let opened = film::Opened {
            scenes: vec![0.0, 1e12],
            ..film::Opened::default()
        };
        let opened = serde_json::to_string(&film::Report::Opened(opened));
        assert!(opened.is_ok_and(|told| !is_read(&told)));
        let is_heard = |told: &str| serde_json::from_str::<Report>(told).is_ok();
        assert!(is_heard(r#"{"Reached":[1,20.5]}"#) && !is_heard(r#"{"Reached":[1,1e19]}"#));
        let mark = |secs| format!(r#"{{"title":null,"start":{{"secs":{secs},"nanos":0}}}}"#);
        assert!(serde_json::from_str::<Mark>(&mark(60)).is_ok());
        assert!(serde_json::from_str::<Mark>(&mark(u64::MAX)).is_err());
    }
}
