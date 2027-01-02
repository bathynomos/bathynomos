//! The series that books make, from their directories and from what they tell: a novel is not
//! one of a series because it is beside another.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::naming::{self, Heading, Kind as Counted, Name};
use crate::{About, Direction, Kind, is_book};

/// The kind of books that a series is shown among.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shelf {
    Novels,
    Manga,
    Comics,
}

/// A book to put in a series.
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    /// Its path below the directory that holds all the books.
    pub path: &'a Path,
    pub about: &'a About,
    pub source: Source,
}

/// Where what is told of a book comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// It is not read yet: only its kind is known.
    Unread,
    Book,
    /// Someone chose its series, which counts before the directory of a comic too.
    Sheet,
}

/// Books that go together, or one that is alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    pub key: Key,
    pub heading: Heading,
    pub shelf: Shelf,
    /// In the order in which they are read.
    pub books: Vec<Volume>,
}

/// A book in its series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// Its place among the books that were given.
    pub index: usize,
    pub name: Name,
}

/// Puts books in series, in alphabetical order.
pub fn arrange<'a>(books: impl IntoIterator<Item = Item<'a>>) -> Vec<Series> {
    let mut groups: BTreeMap<Key, Group<'a>> = BTreeMap::new();
    for (index, item) in books.into_iter().enumerate() {
        let Item { path, about, .. } = item;
        let way = Way::of(path);
        let file = stem(path);
        let Place {
            key,
            heading,
            above,
            name,
        } = place(index, &item, &file, &way);
        let group = groups.entry(key).or_insert_with(|| Group {
            heading,
            shelf: None,
            above: None,
            books: Vec::new(),
        });
        group.shelf = group.shelf.or(way.shelf);
        group.above = group.above.take().or(above);
        group.books.push(Member {
            volume: Volume { index, name },
            path,
            file,
            about,
        });
    }
    let mut series: Vec<Series> = groups
        .into_iter()
        .map(|(key, group)| group.ended(key))
        .collect();
    series.sort_by(|a, b| {
        let titles = naming::title_order(&a.heading.title, &b.heading.title);
        titles.then(a.heading.year.cmp(&b.heading.year))
    });
    series
}

/// What the books of a series have in common, which tells it from the others.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Directory(PathBuf),
    /// The author and the title that books tell, in small letters. Comics have no author here:
    /// those of a series change.
    Told(String, String),
    /// The place of the book among those that were given.
    Alone(usize),
}

/// Where a book goes.
struct Place {
    key: Key,
    /// What the name of its series tells.
    heading: Heading,
    /// The directory of the author, if there is one.
    above: Option<String>,
    name: Name,
}

struct Member<'a> {
    volume: Volume,
    path: &'a Path,
    file: String,
    about: &'a About,
}

struct Group<'a> {
    heading: Heading,
    shelf: Option<Shelf>,
    /// The directory of the author, if there is one.
    above: Option<String>,
    books: Vec<Member<'a>>,
}

impl Group<'_> {
    fn ended(self, key: Key) -> Series {
        let Self {
            mut heading,
            shelf,
            above,
            mut books,
        } = self;
        books.sort_by(|a, b| naming::order(&a.file, &b.file).then_with(|| a.path.cmp(b.path)));
        // Volumes follow their numbers, whatever their files are called.
        let is_volume = |book: &Member| book.volume.name.kind == Counted::Volume;
        if matches!(key, Key::Told(..)) || books.iter().all(is_volume) {
            books.sort_by(|a, b| {
                let numbers = naming::order(&a.volume.name.number, &b.volume.name.number);
                is_volume(b).cmp(&is_volume(a)).then(numbers)
            });
        }
        // What the books say is more exact than the name of the series, and that than the
        // directory above.
        if let Some(book) = books.iter().find(|it| !it.about.authors.is_empty()) {
            heading.authors.clone_from(&book.about.authors);
        } else if heading.authors.is_empty() {
            heading.authors = above
                .into_iter()
                .filter(|it| *it != heading.title)
                .collect();
        }
        let named = books.iter().filter_map(|it| Heading::read(&it.file).year);
        let told = books.iter().filter_map(|it| it.about.year);
        heading.year = heading.year.or(named.min()).or(told.min());
        Series {
            key,
            heading,
            shelf: shelf.unwrap_or_else(|| told_shelf(&books)),
            books: books.into_iter().map(|it| it.volume).collect(),
        }
    }
}

fn told_shelf(books: &[Member]) -> Shelf {
    let is_backwards = |it: &Member| it.about.direction == Some(Direction::RightToLeft);
    if books.iter().all(|it| it.about.kind == Kind::Text) {
        Shelf::Novels
    } else if books.iter().any(is_backwards) {
        Shelf::Manga
    } else {
        Shelf::Comics
    }
}

/// What the directories that lead to a book tell: under a kind there may be authors, and their
/// series under them.
struct Way {
    shelf: Option<Shelf>,
    /// The directory under the kind, that of an author or of a series.
    above: Option<String>,
    /// The same, when it has others.
    author: Option<String>,
    /// That of the book, unless it is one for a whole kind, or that of all the books.
    directory: Option<String>,
}

impl Way {
    fn of(path: &Path) -> Self {
        let parent = path.parent().unwrap_or(Path::new(""));
        let names = parent
            .iter()
            .map(|name| name.to_string_lossy().into_owned());
        let mut names: Vec<String> = names.collect();
        let shelf = names.first().and_then(|name| shelf_of(name));
        if shelf.is_some() {
            names.remove(0);
        }
        let above = names.first().filter(|_| shelf.is_some()).cloned();
        Self {
            shelf,
            author: above.clone().filter(|_| names.len() > 1),
            above,
            directory: names.pop(),
        }
    }
}

/// The directories at the top whose name is that of a kind of books.
fn shelf_of(directory: &str) -> Option<Shelf> {
    match directory.to_lowercase().as_str() {
        "manga" | "mangas" => Some(Shelf::Manga),
        "comic" | "comics" | "bd" => Some(Shelf::Comics),
        "novel" | "novels" | "roman" | "romans" => Some(Shelf::Novels),
        _ => None,
    }
}

fn place(index: usize, item: &Item, file: &str, way: &Way) -> Place {
    let Item {
        path,
        about,
        source,
    } = *item;
    let is_novel = about.kind == Kind::Text;
    if (is_novel || source == Source::Sheet || way.directory.is_none()) && !about.series.is_empty()
    {
        let title = &about.series;
        let above = author_above(way.above.as_ref(), title);
        let author = about.authors.first().or(above.as_ref());
        let author = author.filter(|_| is_novel).map(|it| it.to_lowercase());
        return Place {
            key: Key::Told(author.unwrap_or_default(), title.to_lowercase()),
            heading: Heading {
                title: title.clone(),
                ..Heading::default()
            },
            above,
            name: told_name(about, file),
        };
    }
    if let Some(directory) = &way.directory {
        let name = if is_novel {
            // Its number is that in a series that it does not name.
            Name::read(file, directory)
        } else {
            Name::told(file, directory, &about.number)
        };
        if !is_novel || name.kind != Counted::Other {
            let heading = Heading::read(directory);
            return Place {
                key: Key::Directory(path.parent().unwrap_or(path).to_owned()),
                above: author_above(way.author.as_ref(), &heading.title),
                heading,
                name,
            };
        }
    }
    let mut heading = Heading::read(file);
    if !about.title.is_empty() {
        heading.title.clone_from(&about.title);
        let title = about.title.to_lowercase();
        let is_said = |edition: &String| title.ends_with(&edition.to_lowercase());
        heading.edition = heading.edition.filter(|it| !is_said(it));
    }
    // Until it is read, the directory may as well be that of its series.
    let above = if source == Source::Unread {
        &way.author
    } else {
        &way.above
    };
    Place {
        key: Key::Alone(index),
        above: author_above(above.as_ref(), &heading.title),
        name: Name::titled(&heading.title),
        heading,
    }
}

/// The directory above, unless it is that of the series of this title.
fn author_above(above: Option<&String>, title: &str) -> Option<String> {
    let above = above.filter(|it| *it != title && Heading::read(it).title != title);
    above.cloned()
}

/// The name of a book in the series that it tells.
fn told_name(about: &About, file: &str) -> Name {
    let named = Name::read(file, &about.series);
    let is_told = about.number.starts_with(|c: char| c.is_ascii_digit());
    let counted = if is_told {
        Name::volume(&about.number)
    } else if about.title.is_empty() {
        return named;
    } else if about.kind == Kind::Text || named.number.is_empty() {
        // The file of a novel may well be called by a title such as "1984".
        return Name::titled(&about.title);
    } else {
        named
    };
    let read = Name::read(&about.title, &about.series);
    let title = match read.number.as_str() {
        "" if read.title == about.series => String::new(),
        // "The Lantern, volume 2" tells no more than the number.
        number if number.is_empty() || number == counted.number => read.title,
        _ => about.title.clone(),
    };
    Name { title, ..counted }
}

/// The name of a file without its extension. A directory of pictures may be a book, and have a
/// point in its name.
fn stem(path: &Path) -> String {
    let name = if is_book(path) {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn novel(title: &str, author: &str) -> About {
        About {
            title: title.to_owned(),
            authors: Vec::from_iter((!author.is_empty()).then(|| author.to_owned())),
            ..About::nothing(Kind::Text)
        }
    }

    fn of(series: &str, number: &str, about: About) -> About {
        About {
            series: series.to_owned(),
            number: number.to_owned(),
            ..about
        }
    }

    fn comic() -> About {
        About::nothing(Kind::Pictures)
    }

    fn arranged(books: &[(&str, About)]) -> Vec<Series> {
        arrange(books.iter().map(|(path, about)| Item {
            path: Path::new(*path),
            about,
            source: Source::Book,
        }))
    }

    fn names(series: &Series) -> Vec<(&str, &str)> {
        let names = series.books.iter().map(|it| &it.name);
        names.map(|it| (&*it.number, &*it.title)).collect()
    }

    #[test]
    fn books_make_series_by_where_they_are_and_what_they_tell() {
        let by = About {
            authors: vec!["Ada Morel".to_owned()],
            ..comic()
        };
        let backwards = About {
            direction: Some(Direction::RightToLeft),
            ..comic()
        };
        let series = arranged(&[
            ("Romans/x1.epub", novel("Nine", "Ada Morel")),
            (
                "Romans/Bo Lin/x2.epub",
                of("Boats", "10", novel("Sails", "")),
            ),
            (
                "Romans/Bo Lin/x3.epub",
                of("Boats", "2", novel("Boats 2", "")),
            ),
            ("Bo Lin/x4.epub", novel("Anchor", "Bo Lin")),
            (
                "Romans/Boats/x5.epub",
                of("Boats", "11", novel("Boats Adrift", "Bo Lin")),
            ),
            (
                "Romans/Boats/x6.epub",
                of("Boats", "1", novel("Boats", "Bo Lin")),
            ),
            ("BD/Aube.cbz", by.clone()),
            ("BD/Brume.cbz", by),
            ("Mangas/Eri Kato/Meridian/Meridian T1.cbz", comic()),
            ("Mangas/Eri Kato/Meridian/Meridian T2.cbz", comic()),
            ("Mangas/Citadel/Citadel T1.cbz", comic()),
            ("Blake/Blake T1.cbz", comic()),
            ("Orbit/Orbit T1.cbz", backwards),
            ("Alone (2020).pdf", About::nothing(Kind::Pdf)),
        ]);
        let told = series.iter().map(|it| {
            let Heading { title, authors, .. } = &it.heading;
            let by = authors.join(", ");
            format!("{title} / {by} / {:?} / {}", it.shelf, it.books.len())
        });
        assert_eq!(
            told.collect::<Vec<_>>(),
            [
                "Alone /  / Comics / 1",
                "Anchor / Bo Lin / Novels / 1",
                "Aube / Ada Morel / Comics / 1",
                "Blake /  / Comics / 1",
                "Boats / Bo Lin / Novels / 4",
                "Brume / Ada Morel / Comics / 1",
                "Citadel /  / Manga / 1",
                "Meridian / Eri Kato / Manga / 2",
                "Nine / Ada Morel / Novels / 1",
                "Orbit /  / Manga / 1",
            ]
        );
        assert_eq!(
            names(&series[4]),
            [("1", ""), ("2", ""), ("10", "Sails"), ("11", "Adrift")]
        );
        assert_eq!(series[0].heading.year, Some(2020));
    }

    #[test]
    fn a_directory_tells_which_series_of_a_name_it_is() {
        let series = arranged(&[
            (
                "Lantern, The by Ada Morel (Orchard, 2019)/Lantern, The v02.cbz",
                comic(),
            ),
            (
                "Lantern, The by Bo Lin (Orchard, 2004)/Lantern, The v02.cbz",
                comic(),
            ),
        ]);
        let headings = series.iter().map(|it| &it.heading);
        let told: Vec<_> = headings
            .map(|it| (&*it.title, it.year, &*it.authors[0]))
            .collect();
        assert_eq!(
            told,
            [
                ("The Lantern", Some(2004), "Bo Lin"),
                ("The Lantern", Some(2019), "Ada Morel")
            ]
        );
        assert_eq!(names(&series[0]), [("2", "")]);
    }

    #[test]
    fn volumes_are_in_the_order_of_their_numbers() {
        let files = ["Blake T10", "x 10.5", "Blake T11", "Blake T2"];
        let files = files.map(|name| format!("Blake/{name}.cbz"));
        let books = files.iter().map(|path| (&**path, comic()));
        let mut books: Vec<_> = books.collect();
        // Its name does not tell its number, but the book does.
        books[1].1.number = "10.5".to_owned();
        books.push(("Blake/Blake 11.5", comic()));
        let numbers = |series: &Series| -> Vec<String> {
            let books = series.books.iter();
            books.map(|it| it.name.number.clone()).collect()
        };
        assert_eq!(
            numbers(&arranged(&books)[0]),
            ["2", "10", "10.5", "11", "11.5"]
        );
        // With one that has none, they are in that of their files.
        books.retain(|(path, _)| path.starts_with("Blake/Blake T"));
        books.push(("Blake/Blake Guide.cbz", comic()));
        assert_eq!(numbers(&arranged(&books)[0]), ["", "2", "10", "11"]);
    }

    #[test]
    fn a_comic_beside_strangers_goes_in_the_series_that_it_tells() {
        let series = arranged(&[
            ("Comics/a.cbz", of("Blake", "2", comic())),
            ("Comics/b.cbz", of("Blake", "1", comic())),
            // Its directory was named with care.
            (
                "Comics/Blake Omnibus (2019)/Blake Omnibus v01.cbz",
                of("Blake", "1", comic()),
            ),
        ]);
        assert_eq!(series.len(), 2);
        assert_eq!(names(&series[0]), [("1", ""), ("2", "")]);
        assert_eq!(series[1].heading.edition.as_deref(), Some("Omnibus"));
    }

    #[test]
    fn a_directory_above_is_not_the_author_when_it_is_that_of_the_series() {
        let series = arranged(&[
            ("Comics/Blake (2019)/Blake T1.cbz", comic()),
            ("Manga/Lantern, The/Lantern, The 01.cbz", comic()),
            (
                "Novels/Orbit (2010)/x.epub",
                of("Orbit", "1", novel("Orbit", "")),
            ),
        ]);
        let mut authors = series.iter().map(|it| &it.heading.authors);
        assert!(authors.all(Vec::is_empty));
    }

    #[test]
    fn a_comic_keeps_its_series_when_its_authors_change() {
        let by = |author: &str, title: &str| About {
            authors: vec![author.to_owned()],
            title: title.to_owned(),
            ..of("Blake", "", comic())
        };
        let series = arranged(&[
            ("Comics/Blake T2.cbz", by("Bo Lin", "The Fall")),
            ("Comics/Blake T1.cbz", by("Ada Morel", "The Tower")),
            ("Comics/Blake T3.cbz", of("Blake", "", comic())),
        ]);
        assert_eq!(series.len(), 1);
        assert_eq!(
            names(&series[0]),
            [("1", "The Tower"), ("2", "The Fall"), ("3", "")]
        );
    }

    #[test]
    fn a_book_alone_keeps_what_its_file_is_called() {
        let mut lantern = comic();
        lantern.title = "Lantern".to_owned();
        let series = arranged(&[
            ("Kite by Ada Morel (Orchard, 2019).epub", novel("Kite", "")),
            ("Lantern Omnibus by Bo Lin (Orchard, 2004).cbz", lantern),
        ]);
        let headings = series.iter().map(|it| &it.heading);
        let told: Vec<_> = headings
            .map(|it| (&*it.title, &*it.authors[0], it.edition.as_deref()))
            .collect();
        assert_eq!(
            told,
            [
                ("Kite", "Ada Morel", None),
                ("Lantern", "Bo Lin", Some("Omnibus"))
            ]
        );
    }

    #[test]
    fn a_novel_that_names_no_series_is_alone_whatever_its_number() {
        let series = arranged(&[
            ("Mixed/Even.epub", of("", "1", novel("Even", "Ada Morel"))),
            ("Mixed/Odd.epub", of("", "1", novel("Odd", "Bo Lin"))),
        ]);
        assert_eq!(series.len(), 2);
    }

    #[test]
    fn a_directory_is_not_taken_for_an_author_before_the_book_is_read() {
        let authors = |source| {
            let about = novel("", "");
            let item = Item {
                path: Path::new("Novels/Meridian/Dawn.epub"),
                about: &about,
                source,
            };
            arrange([item]).remove(0).heading.authors
        };
        assert!(authors(Source::Unread).is_empty());
        assert_eq!(authors(Source::Book), ["Meridian"]);
    }

    #[test]
    fn a_novel_without_a_number_comes_after_the_others_of_its_series() {
        let series = arranged(&[
            ("apple.epub", of("Boats", "2", novel("Sails", "Bo Lin"))),
            ("guide.epub", of("Boats", "", novel("Guide", "Bo Lin"))),
            ("zed.epub", of("Boats", "1", novel("Hulls", "Bo Lin"))),
        ]);
        assert_eq!(
            names(&series[0]),
            [("1", "Hulls"), ("2", "Sails"), ("", "Guide")]
        );
    }
}
