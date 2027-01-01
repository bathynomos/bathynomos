//! What books of each format tell about themselves.

use std::io::{Cursor, Write as _};

use bathynomos_book_files::{About, Direction, Error, Kind, read};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

type Outcome = Result<(), Box<dyn std::error::Error>>;

const CONTAINER: (&str, &[u8]) = (
    "META-INF/container.xml",
    br#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#,
);

fn zip(files: &[(&str, &[u8])]) -> zip::result::ZipResult<Cursor<Vec<u8>>> {
    let mut book = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        book.start_file(*name, SimpleFileOptions::default())?;
        book.write_all(content)?;
    }
    let mut book = book.finish()?;
    book.set_position(0);
    Ok(book)
}

fn epub(package: &str) -> zip::result::ZipResult<Cursor<Vec<u8>>> {
    zip(&[CONTAINER, ("OPS/book.opf", package.as_bytes())])
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn nothing(kind: Kind) -> About {
    About {
        kind,
        title: String::new(),
        series: String::new(),
        number: String::new(),
        authors: Vec::new(),
        year: None,
        genres: Vec::new(),
        summary: String::new(),
        language: String::new(),
        direction: None,
    }
}

const STORED: u8 = 0x30;

/// A RAR 4 file that holds these files as they are, but says that they have these flags and
/// were written this way.
fn rar(
    files: &[(&str, &[u8])],
    flags: u8,
    method: u8,
) -> Result<Vec<u8>, std::num::TryFromIntError> {
    let block = |start: Vec<u8>| {
        let check = crc32(&start).to_le_bytes();
        [check[..2].to_vec(), start].concat()
    };
    let mut rar = b"Rar!\x1a\x07\0".to_vec();
    rar.extend(block(vec![0x73, 0, 0, 13, 0, 0, 0, 0, 0, 0, 0]));
    for (name, content) in files {
        let length = u32::try_from(content.len())?.to_le_bytes();
        let mut start = vec![0x74, flags, 0x80];
        start.extend(u16::try_from(32 + name.len())?.to_le_bytes());
        start.extend([length, length].concat());
        // From Unix.
        start.push(3);
        start.extend(crc32(content).to_le_bytes());
        // When, the version and the method.
        start.extend([0, 0, 0x21, 0, 29, method]);
        start.extend(u16::try_from(name.len())?.to_le_bytes());
        start.extend([0; 4]);
        start.extend(name.as_bytes());
        rar.extend(block(start));
        rar.extend(*content);
    }
    Ok(rar)
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
        })
    })
}

#[test]
fn a_comic_tells_about_itself() -> Outcome {
    let info =
        b"<?xml version=\"1.0\"?><ComicInfo><Title>The storm</Title><Series>Lantern</Series>\
        <Number>10.5</Number><Writer>Ada, Bo</Writer><Penciller>Bo</Penciller><Year>1987</Year>\
        <Summary>Cats &amp; witches</Summary><Genre>Magic, Comedy</Genre>\
        <LanguageISO>fr</LanguageISO><Manga>YesAndRightToLeft</Manga>\
        <Pages><Page Image=\"0\"/></Pages></ComicInfo>";
    let expected = About {
        kind: Kind::Pictures,
        title: "The storm".to_owned(),
        series: "Lantern".to_owned(),
        number: "10.5".to_owned(),
        authors: names(&["Ada", "Bo"]),
        year: Some(1987),
        genres: names(&["Magic", "Comedy"]),
        summary: "Cats & witches".to_owned(),
        language: "fr".to_owned(),
        direction: Some(Direction::RightToLeft),
    };
    let files: [(&str, &[u8]); 2] = [("Lantern/01.jpg", b"a page"), ("ComicInfo.xml", info)];
    assert_eq!(read(zip(&files)?)?, expected);
    assert_eq!(read(Cursor::new(rar(&files, 0, STORED)?))?, expected);
    Ok(())
}

#[test]
fn a_comic_that_tells_nothing_or_badly_is_still_one() -> Outcome {
    let page: (&str, &[u8]) = ("01.PNG", b"a page");
    assert_eq!(read(zip(&[page])?)?, nothing(Kind::Pictures));
    for info in [
        &b"<ComicInfo><Summary>Cut"[..],
        b"\xff\xfe",
        // What the format says of a year that is not known.
        b"<ComicInfo><Year>-1</Year></ComicInfo>",
    ] {
        let book = zip(&[page, ("ComicInfo.xml", info)])?;
        assert_eq!(read(book)?, nothing(Kind::Pictures));
    }
    let long = vec![b' '; (8 << 20) + 1];
    let book = zip(&[page, ("ComicInfo.xml", &long)])?;
    assert_eq!(read(book)?, nothing(Kind::Pictures));
    const UNKNOWN: u8 = 0x36;
    let book = rar(&[page, ("ComicInfo.xml", b"<ComicInfo/>")], 0, UNKNOWN)?;
    assert_eq!(read(Cursor::new(book))?, nothing(Kind::Pictures));
    Ok(())
}

#[test]
fn a_novel_tells_about_itself() -> Outcome {
    let package = r##"<package xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata>
        <dc:title>The &amp; sea</dc:title><dc:creator>Morel, Ada</dc:creator><dc:creator>Bo Lin, Jr.</dc:creator>
        <dc:language>en-GB</dc:language><dc:subject>Sea</dc:subject><dc:date>2019-05-04</dc:date>
        <dc:description>&lt;p&gt;Long &lt;b&gt;ago&lt;/b&gt;&lt;/p&gt;</dc:description>
        <meta property="belongs-to-collection" id="c">Boats</meta>
        <meta property="group-position" refines="#c">2.0</meta></metadata></package>"##;
    let expected = About {
        title: "The & sea".to_owned(),
        series: "Boats".to_owned(),
        number: "2".to_owned(),
        authors: names(&["Ada Morel", "Bo Lin, Jr."]),
        year: Some(2019),
        genres: names(&["Sea"]),
        summary: "Long ago".to_owned(),
        language: "en-GB".to_owned(),
        ..nothing(Kind::Text)
    };
    assert_eq!(read(epub(package)?)?, expected);

    let old = r#"<package><metadata><meta name="calibre:series" content="Boats"/>
        <meta name="calibre:series_index" content="3.5"/></metadata></package>"#;
    let expected = About {
        series: "Boats".to_owned(),
        number: "3.5".to_owned(),
        ..nothing(Kind::Text)
    };
    assert_eq!(read(epub(old)?)?, expected);
    Ok(())
}

#[test]
fn only_a_protected_text_is_refused() -> Outcome {
    let read_with = |method: &str| -> zip::result::ZipResult<_> {
        let encryption = format!(
            r#"<encryption><EncryptedData><EncryptionMethod Algorithm="{method}"/></EncryptedData></encryption>"#
        );
        let encryption = ("META-INF/encryption.xml", encryption.as_bytes());
        Ok(read(zip(&[
            CONTAINER,
            ("OPS/book.opf", b"<package/>"),
            encryption,
        ])?))
    };
    // Its typefaces alone are hidden.
    assert!(read_with("http://www.idpf.org/2008/embedding")?.is_ok());
    let protected = read_with("http://www.w3.org/2001/04/xmlenc#aes128-cbc")?;
    assert!(matches!(protected, Err(Error::Closed(_))));

    const ENCRYPTED: u8 = 0x04;
    let protected = rar(&[("1.png", b"a page")], ENCRYPTED, STORED)?;
    assert!(matches!(
        read(Cursor::new(protected)),
        Err(Error::Closed(_))
    ));
    Ok(())
}

#[test]
fn a_pdf_is_a_book_that_tells_nothing() -> Outcome {
    let pdf = b"\n%PDF-1.7\n/Title (Untitled-3.indd)";
    assert_eq!(read(Cursor::new(pdf))?, nothing(Kind::Pdf));
    Ok(())
}

#[test]
fn what_is_not_a_book_is_told_from_a_damaged_one() -> Outcome {
    for other in [&b""[..], b"some text"] {
        assert!(matches!(read(Cursor::new(other)), Err(Error::NotABook)));
    }
    let no_pictures = zip(&[("notes.txt", b"notes")])?;
    assert!(matches!(read(no_pictures), Err(Error::NotABook)));

    let mut cut = zip(&[("1.jpg", &[7; 500])])?.into_inner();
    cut.truncate(cut.len() / 2);
    assert!(matches!(read(Cursor::new(cut)), Err(Error::Damaged(_))));
    let empty = zip(&[(CONTAINER.0, b"<container/>")])?;
    assert!(matches!(read(empty), Err(Error::Damaged(_))));
    Ok(())
}
