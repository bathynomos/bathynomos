//! An EPUB (<https://www.w3.org/TR/epub-33/>), version 2 or 3: a ZIP of web pages, with one
//! file that tells about the book. Nothing in it is run.

use std::io::{Read, Seek};

use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use crate::about::{About, Error, Kind, Result, add, text, whole, year};
use crate::naming::person;
use crate::xml::{Events, attribute, said};

const CONTAINER: &str = "META-INF/container.xml";
/// What says that some files cannot be read as they are.
const ENCRYPTION: &str = "META-INF/encryption.xml";
/// The ways to hide a typeface, which leave the text as it is.
const HIDDEN_FONTS: [&str; 2] = [
    "http://www.idpf.org/2008/embedding",
    "http://ns.adobe.com/pdf/enc#RC",
];
/// What Calibre calls the author of a book that names none, in the languages of its users.
const NOBODY: [&str; 6] = [
    "Unknown",
    "Inconnu(e)",
    "Unbekannt",
    "Desconocido",
    "Sconosciuto",
    "Desconhecido",
];
/// More than what tells about a book ever takes, in bytes: a ZIP may tell any size.
const LARGEST: u64 = 8 << 20;

/// Whether these are the files of an EPUB.
pub(crate) fn is_one<R: Read + Seek>(files: &ZipArchive<R>) -> bool {
    files.index_for_name(CONTAINER).is_some()
}

pub(crate) fn read<R: Read + Seek>(files: &mut ZipArchive<R>) -> Result<About> {
    if is_protected(files) {
        return Err(Error::Closed("it is protected".to_owned()));
    }
    let container = text(&whole(files, CONTAINER, LARGEST)?);
    let package = package_name(&container)
        .ok_or_else(|| Error::Damaged("it does not say what it holds".to_owned()))?;
    Ok(package_about(&text(&whole(files, &package, LARGEST)?)))
}

/// What the file that tells about a book says (OPF), as far as it is well written.
pub(crate) fn package_about(xml: &str) -> About {
    Package::read(xml)
}

/// What is read of the file that tells about a book (OPF), and how far.
struct Package {
    about: About,
    /// What the `meta` that is open says something of.
    property: Option<Property>,
    /// The id of the collection that is the series, as others refer to it.
    series: Option<String>,
}

/// A `meta` of EPUB 3.
struct Property {
    name: String,
    /// What it adds to, as `#id`.
    refines: Option<String>,
    id: Option<String>,
}

impl Package {
    fn read(xml: &str) -> About {
        let mut package = Self {
            about: About::nothing(Kind::Text),
            property: None,
            series: None,
        };
        let mut value = String::new();
        for event in Events::of(xml) {
            match event {
                Event::Start(tag) => {
                    value.clear();
                    if tag.local_name().as_ref() == "meta" {
                        package.open(&tag);
                    }
                }
                Event::End(tag) => {
                    let said = value.split_whitespace().collect::<Vec<_>>().join(" ");
                    package.close(tag.local_name().as_ref(), said);
                    value.clear();
                }
                event => value.extend(said(&event)),
            }
        }
        let mut about = package.about;
        // Calibre writes 1.0.
        if let Some(whole) = about.number.strip_suffix(".0") {
            about.number = whole.to_owned();
        }
        about
    }

    fn open(&mut self, meta: &BytesStart<'_>) {
        self.property = attribute(meta, "property").map(|name| Property {
            name,
            refines: attribute(meta, "refines"),
            id: attribute(meta, "id"),
        });
        let content = || attribute(meta, "content").unwrap_or_default();
        match attribute(meta, "name").as_deref() {
            Some("calibre:series") => self.about.series = content(),
            Some("calibre:series_index") => self.about.number = content(),
            _ => {}
        }
    }

    fn close(&mut self, name: &str, value: String) {
        let about = &mut self.about;
        match name {
            "title" if about.title.is_empty() => about.title = value,
            "creator" if !NOBODY.contains(&&*value) => add(&mut about.authors, &person(&value)),
            "subject" => add(&mut about.genres, &value),
            "description" => about.summary = plain(&value),
            "language" if about.language.is_empty() => about.language = value,
            "date" if about.year.is_none() => about.year = year_of(&value),
            "meta" => {
                let Some(property) = self.property.take() else {
                    return;
                };
                match property.name.as_str() {
                    "belongs-to-collection" if about.series.is_empty() => {
                        about.series = value;
                        self.series = property.id.map(|id| format!("#{id}"));
                    }
                    "group-position"
                        if about.number.is_empty()
                            && property.refines.is_some()
                            && property.refines == self.series =>
                    {
                        about.number = value;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// The year of a date such as `2010-01-01`. Calibre tells the first midnight of a year as it is
/// in UTC, where it may still be the day before.
fn year_of(date: &str) -> Option<i16> {
    let told = date.get(..4).and_then(year)?;
    let hour = date.get(4..).and_then(|rest| rest.strip_prefix("-12-31T"));
    let hour: Option<u8> = hour.and_then(|rest| rest.get(..2)?.parse().ok());
    Some(told + i16::from(hour.is_some_and(|hour| hour >= 12)))
}

/// A summary may be written as HTML.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    for event in Events::of(text) {
        match event {
            Event::End(_) => plain.push(' '),
            event => plain.extend(said(&event)),
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether more than its typefaces is encrypted.
fn is_protected<R: Read + Seek>(files: &mut ZipArchive<R>) -> bool {
    let Ok(xml) = whole(files, ENCRYPTION, LARGEST) else {
        return false;
    };
    let mut is_data = false;
    for event in Events::of(&text(&xml)) {
        let Event::Start(tag) = event else {
            continue;
        };
        match tag.local_name().as_ref() {
            // That of a key is not that of a file.
            "EncryptedData" => is_data = true,
            "EncryptionMethod" if is_data => {
                let method = attribute(&tag, "Algorithm").unwrap_or_default();
                if !HIDDEN_FONTS.contains(&method.as_str()) {
                    return true;
                }
                is_data = false;
            }
            _ => {}
        }
    }
    false
}

fn package_name(container: &str) -> Option<String> {
    Events::of(container).find_map(|event| match event {
        Event::Start(tag) if tag.local_name().as_ref() == "rootfile" => {
            attribute(&tag, "full-path")
        }
        _ => None,
    })
}
