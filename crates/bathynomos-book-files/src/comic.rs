//! `ComicInfo.xml`, what a comic tells about itself
//! (<https://anansi-project.github.io/docs/comicinfo/documentation>).

use quick_xml::events::Event;

use crate::about::{About, Direction, Kind, add, text, year};
use crate::xml::{Events, said};

/// Reads the file, as far as it is well written.
pub(crate) fn read(xml: &[u8]) -> About {
    let xml = text(xml);
    let mut about = About::nothing(Kind::Pictures);
    let mut value = String::new();
    for event in Events::of(&xml) {
        match event {
            Event::Start(_) => value.clear(),
            Event::End(tag) => {
                keep(&mut about, tag.local_name().as_ref(), value.trim());
                value.clear();
            }
            event => value.extend(said(&event)),
        }
    }
    about
}

fn keep(about: &mut About, field: &str, value: &str) {
    let names = value.split(',').map(str::trim);
    match field {
        "Title" => about.title = value.to_owned(),
        "Series" => about.series = value.to_owned(),
        "Number" => about.number = value.to_owned(),
        "Writer" | "Penciller" => names.for_each(|name| add(&mut about.authors, name)),
        "Genre" => names.for_each(|name| add(&mut about.genres, name)),
        "Year" => about.year = year(value),
        "Summary" => about.summary = value.to_owned(),
        "LanguageISO" => about.language = value.to_owned(),
        "Manga" => {
            about.direction = match value {
                "YesAndRightToLeft" => Some(Direction::RightToLeft),
                "No" => Some(Direction::LeftToRight),
                _ => None,
            }
        }
        _ => {}
    }
}
