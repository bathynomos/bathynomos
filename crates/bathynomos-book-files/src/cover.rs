//! The cover of a book, made small: its first page, or the picture that a text names as such.

use std::io::{BufReader, Cursor, Read, Seek};

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageReader, Limits, Rgba, RgbaImage, imageops};
use zip::ZipArchive;

use crate::about::{Error, Format, Result, format, whole};
use crate::{epub, pictures};

/// The most points that a small cover has, across and down: enough for a third of the width of a
/// phone or of an e-reader.
const WIDTH: u32 = 480;
const HEIGHT: u32 = 720;

/// The quality of the JPEG, out of 100.
const QUALITY: u8 = 80;

/// The largest file of a picture that is read, and the most memory that it takes once it is
/// decoded, in bytes.
const LARGEST: u64 = 32 << 20;
const DECODED: u64 = 128 << 20;

/// Reads the cover of the book in `file`, and makes a small JPEG of it. `None` for a book without
/// one, or a PDF, whose pages nothing draws here.
pub(crate) fn read(file: impl Read + Seek) -> Result<Option<Vec<u8>>> {
    let mut file = BufReader::new(file);
    let picture = match format(&mut file)? {
        Format::Rar => pictures::first_in_rar(file, LARGEST)?,
        Format::Zip => {
            let mut files = ZipArchive::new(file)?;
            let name = if epub::is_one(&files) {
                epub::cover(&mut files)?
            } else {
                pictures::first_in_zip(&files)
            };
            match name {
                Some(name) => Some(whole(&mut files, &name, LARGEST)?),
                None => None,
            }
        }
        Format::Pdf => None,
    };
    picture.map(|picture| small(&picture)).transpose()
}

fn small(picture: &[u8]) -> Result<Vec<u8>> {
    let damaged = |error: image::ImageError| Error::Damaged(error.to_string());
    let mut decoder = ImageReader::new(Cursor::new(picture))
        .with_guessed_format()?
        .into_decoder()
        .map_err(damaged)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODED);
    // A small file can declare any size.
    limits
        .reserve(decoder.total_bytes())
        .and_then(|()| decoder.set_limits(limits))
        .map_err(damaged)?;
    let orientation = decoder.orientation().map_err(damaged)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(damaged)?;
    let (width, height) = match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (HEIGHT, WIDTH),
        _ => (WIDTH, HEIGHT),
    };
    if image.width() > width || image.height() > height {
        image = image.thumbnail(width, height);
    }
    image.apply_orientation(orientation);
    // What is transparent shows the paper.
    let mut page = RgbaImage::from_pixel(image.width(), image.height(), Rgba([u8::MAX; 4]));
    imageops::overlay(&mut page, &image, 0, 0);
    let mut jpeg = Vec::new();
    DynamicImage::from(page)
        .into_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, QUALITY))
        .map_err(damaged)?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use image::{ImageFormat, Rgb, RgbImage};
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    type Outcome<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn picture(width: u32, height: u32, color: [u8; 3], format: ImageFormat) -> Outcome<Vec<u8>> {
        let mut file = Cursor::new(Vec::new());
        RgbImage::from_pixel(width, height, Rgb(color)).write_to(&mut file, format)?;
        Ok(file.into_inner())
    }

    fn zip(files: &[(&str, &[u8])]) -> Outcome<Cursor<Vec<u8>>> {
        let mut book = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            book.start_file(*name, SimpleFileOptions::default())?;
            book.write_all(content)?;
        }
        Ok(Cursor::new(book.finish()?.into_inner()))
    }

    /// The size and the color of the small cover.
    fn shown(book: Cursor<Vec<u8>>) -> Outcome<Option<(u32, u32, [u8; 3])>> {
        let Some(cover) = read(book)? else {
            return Ok(None);
        };
        let cover = image::load_from_memory_with_format(&cover, ImageFormat::Jpeg)?.into_rgb8();
        let Rgb(color) = *cover.get_pixel(0, 0);
        // A JPEG changes the colors a little.
        let color = color.map(|it| if it > 127 { 255 } else { 0 });
        Ok(Some((cover.width(), cover.height(), color)))
    }

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    #[test]
    fn a_comic_shows_its_first_page_made_small() -> Outcome {
        let first = picture(1200, 1800, RED, ImageFormat::WebP)?;
        let other = picture(100, 100, BLUE, ImageFormat::Png)?;
        let book = zip(&[
            ("__MACOSX/._1.jpg", b"nothing"),
            ("10.png", &other),
            ("0.png/", b""),
            ("2.webp", &first),
        ])?;
        assert_eq!(shown(book)?, Some((480, 720, RED)));
        // One that is small enough stays as large as it is.
        let book = zip(&[("1.png", &other)])?;
        assert_eq!(shown(book)?, Some((100, 100, BLUE)));
        let mut clear = Cursor::new(Vec::new());
        RgbaImage::new(10, 10).write_to(&mut clear, ImageFormat::Png)?;
        let book = zip(&[("1.png", clear.get_ref())])?;
        assert_eq!(shown(book)?, Some((10, 10, [255; 3])));
        Ok(())
    }

    #[test]
    fn a_novel_shows_the_picture_that_it_names() -> Outcome {
        const CONTAINER: &str =
            r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#;
        let cover = picture(200, 300, RED, ImageFormat::Jpeg)?;
        let other = picture(200, 300, BLUE, ImageFormat::Jpeg)?;
        let shown_by = |package: &str| {
            shown(zip(&[
                ("META-INF/container.xml", CONTAINER.as_bytes()),
                ("OPS/book.opf", package.as_bytes()),
                ("OPS/a.jpg", &other),
                ("images/the cover.jpg", &cover),
            ])?)
        };
        let is_red = Some((200, 300, RED));
        for package in [
            // EPUB 3, EPUB 2, then one that only names its file so.
            r#"<item id="a" href="a.jpg" media-type="image/jpeg"/>
               <item id="b" href="../images/the%20cover.jpg" media-type="image/jpeg" properties="cover-image"/>"#,
            r#"<meta name="cover" content="b"/>
               <item id="a" href="a.jpg" media-type="image/jpeg"/>
               <item id="b" href="../images/the%20cover.jpg" media-type="image/jpeg"/>"#,
            r#"<item id="a" href="a.jpg" media-type="image/jpeg"/>
               <item id="c" href="cover.xhtml" media-type="application/xhtml+xml"/>
               <item id="d" href="cover.svg" media-type="image/svg+xml"/>
               <item id="discovery" href="a.jpg" media-type="image/jpeg"/>
               <item id="b" href="../images/the%20cover.jpg" media-type="image/jpeg"/>"#,
        ] {
            assert_eq!(shown_by(&format!("<package>{package}</package>"))?, is_red);
        }
        let without = r#"<package><item id="a" href="a.jpg" media-type="image/jpeg"/></package>"#;
        assert_eq!(shown_by(without)?, None);
        let gone = r#"<package><meta name="cover" content="b"/></package>"#;
        assert_eq!(shown_by(gone)?, None);
        Ok(())
    }

    #[test]
    fn a_picture_that_would_fill_the_memory_is_refused() -> Outcome {
        let mut large = picture(1, 1, RED, ImageFormat::Bmp)?;
        large[18..26].copy_from_slice(&[0x40, 0x9c, 0, 0, 0x40, 0x9c, 0, 0]);
        for page in [&large[..], b"no picture"] {
            let refused = read(zip(&[("1.bmp", page)])?);
            assert!(matches!(refused, Err(Error::Damaged(_))));
        }
        assert_eq!(read(Cursor::new(b"%PDF-1.7"))?, None);
        Ok(())
    }
}
