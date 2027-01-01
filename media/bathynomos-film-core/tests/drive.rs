//! Finds what belongs to the films of drives: their images and descriptions.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};

use bathynomos_film_core::artwork::Place;
use bathynomos_film_core::descriptions::{self, Nfo};
use bathynomos_film_core::drive::{self, Contents, Drive, Written};
use bathynomos_film_core::library::Library;
use bathynomos_film_core::pictures::Kind;

type Error = Box<dyn std::error::Error>;

/// The drive whose files are `files`. An image holds its own place.
fn drive(files: &[&str]) -> Result<Vec<(String, Kind, String)>, Error> {
    let drive = tempfile::tempdir()?;
    for place in files {
        let path = drive.path().join(place);
        fs::create_dir_all(path.parent().ok_or("no directory")?)?;
        if path.extension().is_some_and(|it| it == "mkv") {
            File::create(path)?.set_len(1 << 20)?;
        } else {
            fs::write(path, place)?;
        }
    }
    let films = Contents::Video(Written::default());
    let drive = Drive::new(
        &drive::find(&[drive.path().into()]),
        |_| Some(&films),
        |_| None,
    );
    let library = drive.library(|_| None);
    let names = names(&library);
    let mut pictures = Vec::new();
    for ((kind, of), art) in drive.gallery().iter() {
        let shown = if art.place == Place::Image {
            fs::read_to_string(&art.path)?
        } else {
            let name = art.path.file_name().and_then(|it| it.to_str());
            format!("from {}", name.unwrap_or_default())
        };
        pictures.push((names[of.as_str()].clone(), *kind, shown));
    }
    pictures.sort_by_key(|(of, kind, _)| (of.clone(), format!("{kind:?}")));
    Ok(pictures)
}

/// By the identifiers of the titles and of the episodes.
fn names(library: &Library) -> BTreeMap<&str, String> {
    let titles = library.titles.iter();
    let titles = titles.map(|title| (title.id.as_str(), title.name.clone()));
    let episodes = library.episodes.values().flatten();
    let episodes = episodes.map(|it| {
        let number = it.episode.number.unwrap_or_default();
        (it.video.as_str(), number.to_string())
    });
    titles.chain(episodes).collect()
}

fn expected(pictures: &[(&str, Kind, &str)]) -> Vec<(String, Kind, String)> {
    let pictures = pictures.iter();
    pictures
        .map(|(of, kind, shown)| ((*of).to_owned(), *kind, (*shown).to_owned()))
        .collect()
}

#[test]
fn a_film_has_the_images_beside_it() -> Result<(), Error> {
    let pictures = drive(&[
        "poster.jpg",
        "Films/folder.jpg",
        "Films/Bare.mkv",
        "Films/Named.mkv",
        "Films/named.JPG",
        "Films/Named-fanart.png",
        "Films/Alone/Alone.mkv",
        "Films/Alone/Poster.jpg",
        "Films/Alone/cover.jpg",
        "Films/Alone/logo.png",
        "Films/Alone/notes.txt",
    ])?;
    assert_eq!(
        pictures,
        expected(&[
            ("Alone", Kind::Backdrop, "from Alone.mkv"),
            ("Alone", Kind::Logo, "Films/Alone/logo.png"),
            ("Alone", Kind::Poster, "Films/Alone/Poster.jpg"),
            ("Bare", Kind::Backdrop, "from Bare.mkv"),
            ("Named", Kind::Backdrop, "Films/Named-fanart.png"),
            ("Named", Kind::Poster, "Films/named.JPG"),
        ])
    );
    Ok(())
}

#[test]
fn a_series_has_the_images_of_its_directory() -> Result<(), Error> {
    let pictures = drive(&[
        "Series/poster.jpg",
        "Series/Example (2005)/poster.jpg",
        "Series/Example (2005)/fanart.jpg",
        "Series/Example (2005)/Season 1/Example S01E01.mkv",
        "Series/Example (2005)/Season 1/Example S01E01-thumb.jpg",
        "Series/Example (2005)/Season 1/Example S01E02.mkv",
    ])?;
    assert_eq!(
        pictures,
        expected(&[
            (
                "1",
                Kind::Still,
                "Series/Example (2005)/Season 1/Example S01E01-thumb.jpg"
            ),
            ("2", Kind::Still, "from Example S01E02.mkv"),
            (
                "Example",
                Kind::Backdrop,
                "Series/Example (2005)/fanart.jpg"
            ),
            ("Example", Kind::Poster, "Series/Example (2005)/poster.jpg"),
        ])
    );
    Ok(())
}

#[test]
fn the_files_beside_the_videos_tell_what_they_are() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    for (file, text) in [
        ("One/one.mkv", ""),
        (
            "One/movie.nfo",
            "<movie><title>First</title><plot>A film.</plot></movie>",
        ),
        ("Two/two.mkv", ""),
        ("Two/three.mkv", ""),
        // Of which of them, nobody knows.
        ("Two/movie.nfo", "<movie><title>Wrong</title></movie>"),
        (
            "Two/three.nfo",
            "<movie><title>Third</title><director>Ann Lee</director></movie>",
        ),
        ("Show/S01E01.mkv", ""),
        (
            "Show/S01E01.nfo",
            "<episodedetails><title>Pilot</title><plot>It starts.</plot></episodedetails>",
        ),
        (
            "Show/tvshow.nfo",
            "<tvshow><title>The Show</title><year>2001</year></tvshow>",
        ),
        ("Show/poster.jpg", "poster"),
        // Of the one that has the name of the directory.
        ("Show/Other/Other S01E01.mkv", ""),
        ("One/one.nfo", "https://films.example.org/1"),
    ] {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().ok_or("no directory")?)?;
        if text.is_empty() {
            File::create(&path)?.set_len(1 << 20)?;
        } else {
            fs::write(&path, text)?;
        }
    }
    let files = drive::find(&[root.path().into()]);
    let read = files
        .videos
        .iter()
        .map(|video| (video.id.clone(), Contents::Video(Written::default())));
    let read: HashMap<_, _> = read.collect();
    let told = files
        .descriptions()
        .map(|nfo| Ok((nfo.path.clone(), descriptions::read(&nfo.path)?)));
    let told: HashMap<_, _> = told.collect::<Result<_, Error>>()?;
    let bare = Drive::new(&files, |video| read.get(&video.id), |_| None).library(|_| None);
    let told = |nfo: &Nfo| told.get(&nfo.path)?.as_ref();
    let library = Drive::new(&files, |video| read.get(&video.id), told).library(|_| None);
    let ids = |library: &Library| -> BTreeSet<_> {
        library
            .titles
            .iter()
            .map(|title| title.id.clone())
            .collect()
    };
    assert_eq!(ids(&library), ids(&bare));
    let names: Vec<_> = library.titles.iter().map(|title| &title.name).collect();
    assert_eq!(names, ["First", "Other", "The Show", "Third", "two"]);
    let [first, _, show, third, _] = &library.titles[..] else {
        return Err("other titles".into());
    };
    assert_eq!(first.synopsis, "A film.");
    assert_eq!(library.people[&third.id].makers, ["Ann Lee"]);
    assert_eq!(show.year, Some(2001));
    // The name of the directory still finds them.
    assert!(show.pictures.poster.is_some());
    let pilot = &library.episodes(&show.id)[0];
    assert_eq!(
        (&*pilot.episode.name, &*pilot.synopsis),
        ("Pilot", "It starts.")
    );
    Ok(())
}
