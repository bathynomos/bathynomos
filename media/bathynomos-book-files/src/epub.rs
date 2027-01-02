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
    let (_, package) = open(files)?;
    Ok(package_about(&package))
}

/// The name and the text of the file that tells about the book.
fn open<R: Read + Seek>(files: &mut ZipArchive<R>) -> Result<(String, String)> {
    if is_protected(files) {
        return Err(Error::Closed("it is protected".to_owned()));
    }
    let container = text(&whole(files, CONTAINER, LARGEST)?);
    let name = package_name(&container)
        .ok_or_else(|| Error::Damaged("it does not say what it holds".to_owned()))?;
    let package = text(&whole(files, &name, LARGEST)?);
    Ok((name, package))
}

/// The name of the picture that is the cover, if the book has it.
#[cfg(feature = "confined")]
pub(crate) fn cover<R: Read + Seek>(files: &mut ZipArchive<R>) -> Result<Option<String>> {
    let (package_name, package) = open(files)?;
    let Some(href) = cover_link(&package) else {
        return Ok(None);
    };
    let name = linked(&package_name, &href);
    Ok(files.index_for_name(&name).map(|_| name))
}

/// Where the file that tells about a book says that its cover is: in the way of EPUB 3, in that
/// of EPUB 2, or by a name.
#[cfg(feature = "confined")]
fn cover_link(package: &str) -> Option<String> {
    let mut told = None;
    let mut pictures = Vec::new();
    for event in Events::of(package) {
        let Event::Start(tag) = event else {
            continue;
        };
        let value = |name| attribute(&tag, name).unwrap_or_default();
        match tag.local_name().as_ref() {
            "meta" if value("name") == "cover" => told = Some(value("content")),
            "item" if is_picture(&value("media-type")) => {
                pictures.push((value("id"), value("href"), value("properties")));
            }
            _ => {}
        }
    }
    let is_cover = |properties: &str| properties.split(' ').any(|it| it == "cover-image");
    let mut all = pictures.iter();
    let found = (all.clone().find(|(_, _, properties)| is_cover(properties)))
        .or_else(|| all.clone().find(|(id, ..)| Some(id) == told.as_ref()))
        .or_else(|| all.find(|(id, href, _)| is_called_so(id) || is_called_so(&unescaped(href))));
    found.map(|(_, href, _)| href.clone())
}

/// Whether pictures of this type can be decoded: an SVG is a drawing.
#[cfg(feature = "confined")]
fn is_picture(media_type: &str) -> bool {
    media_type.starts_with("image/") && !media_type.starts_with("image/svg")
}

/// Whether a word of the name says so, as in `book-cover.jpg` and not in `discovery.jpg`.
#[cfg(feature = "confined")]
fn is_called_so(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name).to_lowercase();
    let mut words = name.split(|letter: char| !letter.is_alphanumeric());
    words.any(|word| word.starts_with("cover") || word == "bookcover")
}

/// The name of the file that `href` leads to, from the file `from`.
#[cfg(feature = "confined")]
fn linked(from: &str, href: &str) -> String {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    let href = unescaped(href);
    for part in href.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The text of a link, where `%20` stands for a space.
#[cfg(feature = "confined")]
fn unescaped(link: &str) -> String {
    let mut bytes = Vec::with_capacity(link.len());
    let mut rest = link.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let digits = after.get(..2).filter(|_| *first == b'%');
        let digits = digits.and_then(|digits| str::from_utf8(digits).ok());
        let escaped = digits.and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(escaped.unwrap_or(*first));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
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
