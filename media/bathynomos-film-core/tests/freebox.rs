//! Reads a box that gives the answers of a Freebox, cut down to the fields that
//! are read.

use bathynomos_film_core::freebox::Freebox;
use jiff::Timestamp;
use serde_json::{Value, json};

#[path = "../../bathynomos-kit/tests/server/mod.rs"]
mod server;

use server::serve;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn answer(path: &str) -> Option<Value> {
    Some(match path {
        "/api_version" => return Some(json!({ "api_version": "8.2", "api_base_url": "/api/" })),
        "/api/v8/tv/bouquets" => json!([{ "id": 7, "name": "All" }, { "id": 9, "name": "Few" }]),
        "/api/v8/tv/bouquets/7/channels" => json!([
            { "uuid": "sea", "number": 2, "sub_number": 0, "available": true },
            { "uuid": "north", "number": 3, "sub_number": 1, "available": true },
        ]),
        "/api/v8/tv/channels" => json!({
            "sea": { "uuid": "sea", "name": "Sea", "logo_url": "/api/v8/tv/img/sea.png" },
        }),
        "/api/v8/tv/epg/by_time/7200" => json!({ "sea": {
            "a": { "id": "a", "date": 9000, "duration": 600, "title": "Tides", "sub_title": "Low",
                "desc": "The moon.", "picture": "/api/v8/tv/img/tides.jpg" },
            "b": { "id": "b", "date": 9600, "duration": 0, "title": "Nothing" },
            "c": { "id": "c", "date": i64::MAX, "duration": i64::MAX, "title": "Never" },
        }}),
        _ => return None,
    })
    .map(|result| json!({ "success": true, "result": result }))
}

#[test]
fn the_channels_have_their_logos_and_their_programmes() -> TestResult {
    let address = serve(|request| match answer(&request.path) {
        Some(answer) if request.query.is_empty() => (200, answer),
        _ => (404, json!({ "success": false })),
    })?;
    let freebox = Freebox::find(&address)?;
    let about = freebox.about()?;
    assert_eq!(about["2"].logo.as_deref(), Some("/api/v8/tv/img/sea.png"));
    assert_eq!((&*about["3.1"].id, &about["3.1"].logo), ("north", &None));

    let programmes = freebox.programmes(Timestamp::from_second(9100)?)?;
    let [tides] = &programmes[..] else {
        return Err(format!("{programmes:?}").into());
    };
    assert_eq!((&*tides.channel, &*tides.name), ("sea", "Tides"));
    assert_eq!(tides.episode.as_deref(), Some("Low"));
    assert_eq!(tides.end, Timestamp::from_second(9600)?);
    Ok(())
}

#[test]
fn what_is_no_freebox_is_told() -> TestResult {
    let address = serve(|_| (200, json!({ "another": "box" })))?;
    assert!(Freebox::find(&address).is_err());
    Ok(())
}
