//! Where the player is among the pages, and what each press asks for.

use std::collections::HashSet;

use bathynomos_controller::buttons::Button;
use bathynomos_film_core::library::sort_key;
use jiff::Timestamp;

use crate::home::Home;
use crate::page::{About, Action, Entry, Heading, Layout, Page, Section};
use crate::title::{Id, Medium, Title};

/// All that the player has.
#[derive(Debug, Clone, Default)]
pub struct Collection {
    /// What the player goes on with.
    pub started: Vec<Title>,
    pub held: Vec<Title>,
}

/// What a title tells on its page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Told {
    /// Such as who made it and when.
    pub facts: Vec<String>,
    pub summary: String,
    /// The player is in the middle of it.
    pub is_under_way: bool,
    pub sections: Vec<Section>,
}

/// What is asked of the program.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// To tell what this title holds: its page has just opened.
    Tell(Id),
    /// To play it from the place that was left.
    Open(Box<Title>),
    /// To do this with the title of the page.
    Act(Action, Box<Title>),
    /// To show what can be done with it.
    Options(Id),
    /// To leave multimedia.
    Leave,
}

/// What came of a press.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Nothing moves that way.
    Still,
    Moved,
    Asked(Ask),
}

fn actions() -> Section {
    Section {
        heading: Heading::Actions,
        layout: Layout::Line,
        entries: vec![Entry::Action(Action::Open)],
    }
}

#[derive(Debug, Clone)]
pub struct Space {
    collection: Collection,
    home: Home,
    /// From the home to the page that shows.
    pages: Vec<Page>,
}

impl Space {
    pub fn new(collection: Collection, now: Timestamp) -> Self {
        let mut space = Self {
            collection: Collection::default(),
            home: Home::default(),
            pages: vec![Page::new(About::Home, Vec::new())],
        };
        space.renew(collection, now);
        space
    }

    /// From the home to the one that shows.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// The one that shows.
    pub fn page(&self) -> &Page {
        &self.pages[self.pages.len() - 1]
    }

    fn page_mut(&mut self) -> &mut Page {
        let last = self.pages.len() - 1;
        &mut self.pages[last]
    }

    /// The media that have a page.
    pub fn media(&self) -> &[Medium] {
        &self.home.media
    }

    /// Titles of a medium whose covers tell of it, the last left first.
    pub fn sample(&self, medium: Medium, most: usize) -> Vec<&Title> {
        let titles = self.home.resumed.iter().chain(&self.collection.held);
        let mut seen = HashSet::new();
        titles
            .filter(|title| title.medium == medium && seen.insert(title.page()))
            .take(most)
            .collect()
    }

    /// Changes what the player has, under every page.
    pub fn renew(&mut self, collection: Collection, now: Timestamp) {
        self.home = Home::new(&collection.started, &collection.held, now);
        self.collection = collection;
        for place in 0..self.pages.len() {
            let sections = match &self.pages[place].about {
                About::Home => self.of_home(),
                About::Medium(medium) => self.of_medium(*medium),
                About::Title(_) => continue,
            };
            self.pages[place].renew(sections);
        }
    }

    /// Fills the pages of a title with what it holds.
    pub fn tell(&mut self, id: &Id, told: &Told) {
        for page in self.pages.iter_mut().filter(|page| page.is_of(id)) {
            page.facts.clone_from(&told.facts);
            page.summary.clone_from(&told.summary);
            page.is_under_way = told.is_under_way;
            page.renew([&[actions()], &told.sections[..]].concat());
        }
    }

    /// The grid of the page that shows has that many `columns`.
    pub fn press(&mut self, button: Button, columns: usize) -> Outcome {
        match button {
            Button::Confirm => self.confirm(),
            Button::Back if self.pages.len() > 1 => {
                self.pages.pop();
                Outcome::Moved
            }
            Button::Back => Outcome::Asked(Ask::Leave),
            Button::Menu => self.options(),
            Button::Previous | Button::Next => self.turn(button == Button::Next),
            _ if self.page_mut().walk(button, columns) => Outcome::Moved,
            _ => Outcome::Still,
        }
    }

    /// A finger touched an entry.
    pub fn touch(&mut self, section: usize, place: usize) -> Outcome {
        if self.page_mut().point(section, place) {
            self.confirm()
        } else {
            Outcome::Still
        }
    }

    /// A finger stayed on an entry.
    pub fn hold(&mut self, section: usize, place: usize) -> Outcome {
        if self.page_mut().point(section, place) {
            self.options()
        } else {
            Outcome::Still
        }
    }

    /// Goes to the page of a medium, in place of that of another.
    pub fn go_to(&mut self, medium: Medium) {
        if matches!(self.page().about, About::Medium(_)) {
            self.pages.pop();
        }
        let sections = self.of_medium(medium);
        self.pages.push(Page::new(About::Medium(medium), sections));
    }

    fn confirm(&mut self) -> Outcome {
        let Some((heading, entry)) = self.page().focused() else {
            return Outcome::Still;
        };
        match entry.clone() {
            Entry::Medium(medium) => {
                self.go_to(medium);
                Outcome::Moved
            }
            Entry::Action(action) => match &self.page().about {
                About::Title(title) => Outcome::Asked(Ask::Act(action, title.clone())),
                _ => Outcome::Still,
            },
            Entry::Title(title) if heading.plays() => Outcome::Asked(Ask::Open(title)),
            Entry::Title(title) => {
                let id = title.id.clone();
                self.pages
                    .push(Page::new(About::Title(title), vec![actions()]));
                Outcome::Asked(Ask::Tell(id))
            }
        }
    }

    fn options(&self) -> Outcome {
        let id = match (self.page().focused(), &self.page().about) {
            (Some((_, Entry::Title(title))), _) => &title.id,
            (Some((_, Entry::Action(_))), About::Title(title)) => &title.id,
            _ => return Outcome::Still,
        };
        Outcome::Asked(Ask::Options(id.clone()))
    }

    /// Goes from the page of a medium to the one beside it.
    fn turn(&mut self, is_next: bool) -> Outcome {
        let About::Medium(medium) = self.page().about else {
            return Outcome::Still;
        };
        let mut media = self.home.media.iter();
        let beside = if is_next {
            media.find(|it| **it > medium)
        } else {
            media.rfind(|it| **it < medium)
        };
        match beside.copied() {
            Some(medium) => {
                self.go_to(medium);
                Outcome::Moved
            }
            None => Outcome::Still,
        }
    }

    fn of_home(&self) -> Vec<Section> {
        let Home {
            resumed,
            new,
            media,
        } = &self.home;
        vec![
            Section::of_titles(Heading::Resumed, Layout::Line, resumed.clone()),
            Section::of_titles(Heading::New, Layout::Line, new.clone()),
            Section {
                heading: Heading::Media,
                layout: Layout::Grid,
                entries: media.iter().copied().map(Entry::Medium).collect(),
            },
        ]
    }

    fn of_medium(&self, medium: Medium) -> Vec<Section> {
        let started = Home::new(&self.collection.started, &[], Timestamp::UNIX_EPOCH).resumed;
        let of_medium = started.into_iter().filter(|title| title.medium == medium);
        let (next, resumed): (Vec<_>, Vec<_>) =
            of_medium.partition(|title| title.reached.is_some_and(|reached| reached.share == 0.0));
        let held = self.collection.held.iter();
        let (mut new, mut all): (Vec<_>, Vec<_>) = held
            .filter(|title| title.medium == medium)
            .cloned()
            .partition(|title| matches!(title.id, Id::PodcastEpisode(_)));
        new.sort_by_key(|title| std::cmp::Reverse(title.added));
        all.sort_by_cached_key(|title| sort_key(&title.name));
        vec![
            Section::of_titles(Heading::Resumed, Layout::Line, resumed),
            Section::of_titles(Heading::Next, Layout::Line, next),
            Section::of_titles(Heading::New, Layout::List, new),
            Section::of_titles(Heading::All, Layout::Grid, all),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title::{Pictures, Reached};

    fn title(medium: Medium, name: &str) -> Title {
        Title {
            id: Id::Film(name.to_owned()),
            part_of: None,
            medium,
            name: name.to_owned(),
            number: None,
            by: String::new(),
            length: None,
            added: None,
            reached: None,
            pictures: Pictures::default(),
        }
    }

    fn left(medium: Medium, name: &str, share: f64) -> Title {
        Title {
            reached: Some(Reached { share, at: None }),
            ..title(medium, name)
        }
    }

    fn collection() -> Collection {
        let episode = Title {
            id: Id::PodcastEpisode("episode".to_owned()),
            ..title(Medium::Podcasts, "Episode")
        };
        Collection {
            started: vec![
                left(Medium::Books, "Volume 4", 0.0),
                left(Medium::Books, "Volume 2", 0.5),
            ],
            held: vec![
                title(Medium::Books, "Zig"),
                title(Medium::Books, "Alix"),
                title(Medium::Podcasts, "Waves"),
                episode,
            ],
        }
    }

    fn space() -> Space {
        Space::new(collection(), Timestamp::UNIX_EPOCH)
    }

    fn shown(space: &Space) -> Vec<(Heading, Vec<&str>)> {
        let sections = space.page().sections().iter();
        sections
            .map(|section| {
                let titles = section.entries.iter().filter_map(Entry::title);
                (section.heading, titles.map(|it| &it.name[..]).collect())
            })
            .collect()
    }

    fn id(name: &str) -> Id {
        Id::Film(name.to_owned())
    }

    #[test]
    fn a_medium_tells_what_goes_on_then_what_follows_then_all_of_it() {
        let mut space = space();
        space.go_to(Medium::Books);
        let expected = [
            (Heading::Resumed, vec!["Volume 2"]),
            (Heading::Next, vec!["Volume 4"]),
            (Heading::All, vec!["Alix", "Zig"]),
        ];
        assert_eq!(shown(&space), expected);
        assert_eq!(space.press(Button::Previous, 4), Outcome::Moved);
        let expected = [
            (Heading::New, vec!["Episode"]),
            (Heading::All, vec!["Waves"]),
        ];
        assert_eq!(shown(&space), expected);
        assert_eq!(space.press(Button::Previous, 4), Outcome::Still);
        space.press(Button::Back, 4);
        assert_eq!(space.page().about, About::Home);
    }

    #[test]
    fn what_goes_on_plays_at_once_and_the_rest_has_a_page() {
        let mut space = space();
        let played = space.press(Button::Confirm, 2);
        assert_eq!(
            played,
            Outcome::Asked(Ask::Open(Box::new(left(Medium::Books, "Volume 4", 0.0))))
        );
        // The last medium, which is that of the books.
        space.press(Button::Down, 2);
        space.press(Button::Right, 2);
        assert_eq!(space.press(Button::Confirm, 2), Outcome::Moved);
        assert_eq!(space.page().about, About::Medium(Medium::Books));
        let opened = space.touch(2, 1);
        assert_eq!(opened, Outcome::Asked(Ask::Tell(id("Zig"))));
        let act = space.press(Button::Confirm, 2);
        assert_eq!(
            act,
            Outcome::Asked(Ask::Act(
                Action::Open,
                Box::new(title(Medium::Books, "Zig"))
            ))
        );
        space.press(Button::Back, 2);
        let options = space.press(Button::Menu, 2);
        assert_eq!(options, Outcome::Asked(Ask::Options(id("Zig"))));
        space.press(Button::Back, 2);
        assert_eq!(space.press(Button::Menu, 2), Outcome::Still);
        assert_eq!(space.press(Button::Back, 2), Outcome::Asked(Ask::Leave));
    }

    #[test]
    fn a_part_plays_from_the_page_of_its_title() {
        let mut space = space();
        space.go_to(Medium::Books);
        space.touch(2, 0);
        let part = title(Medium::Books, "Volume 1");
        let parts = Section::of_titles(Heading::Parts, Layout::Line, [part.clone()]);
        let told = Told {
            sections: vec![parts],
            ..Told::default()
        };
        space.tell(&id("Alix"), &told);
        assert_eq!(space.touch(1, 0), Outcome::Asked(Ask::Open(Box::new(part))));
        assert_eq!(space.touch(1, 1), Outcome::Still);
    }

    #[test]
    fn what_changes_under_the_pages_leaves_the_player_there() {
        let mut space = space();
        space.go_to(Medium::Books);
        space.press(Button::Down, 2);
        space.press(Button::Down, 2);
        let mut collection = collection();
        collection.started.clear();
        collection.held.push(title(Medium::Books, "Aaron"));
        space.renew(collection, Timestamp::UNIX_EPOCH);
        assert_eq!(
            shown(&space),
            [(Heading::All, vec!["Aaron", "Alix", "Zig"])]
        );
        let focused = space.page().focused().and_then(|(_, it)| it.title());
        assert_eq!(focused.map(|title| &title.name[..]), Some("Alix"));
    }

    #[test]
    fn the_focus_follows_a_title_that_is_begun() {
        let now = Timestamp::UNIX_EPOCH;
        let new = |name| Title {
            added: Some(now),
            ..title(Medium::Books, name)
        };
        let held = vec![new("Alix"), new("Zig")];
        let collection = |started| Collection {
            started,
            held: held.clone(),
        };
        let mut space = Space::new(collection(Vec::new()), now);
        let focused = |space: &Space| {
            let (heading, entry) = space.page().focused()?;
            Some((heading, entry.title()?.name.clone()))
        };
        assert!(space.page_mut().point(0, 1));
        let before = focused(&space);
        assert_eq!(before.as_ref().map(|it| it.0), Some(Heading::New));
        let name = before.map(|it| it.1).unwrap_or_default();
        space.renew(collection(vec![left(Medium::Books, &name, 0.5)]), now);
        assert_eq!(focused(&space), Some((Heading::Resumed, name)));
    }
}
