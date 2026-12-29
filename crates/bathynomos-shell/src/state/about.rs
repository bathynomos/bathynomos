//! The pages of Settings > System > About: the legal notices, and the licences of
//! what the console is made of (`docs/design/content.md`, "About").

use bathynomos_components::Component;

use super::jump::first_of_letter;
use super::settings::{AboutRow, Place};
use super::{Accepts, Act, Direction, Effect, Screen, Shell, step_in};
use crate::library::initial;

/// How far a press scrolls a page of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollStep {
    Line,
    /// What shows of it.
    Page,
}

/// The ends of the page of text open that show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextEnds {
    pub start: bool,
    pub end: bool,
}

impl TextEnds {
    /// Of a page that opens, until the view tells.
    pub(super) const OPENED: Self = Self {
        start: true,
        end: false,
    };
}

impl Shell {
    /// What the console is made of, once its list was opened.
    pub fn components(&self) -> &[Component] {
        &self.components
    }

    pub fn text_ends(&self) -> TextEnds {
        self.text_ends
    }

    pub(super) fn act_about(&mut self, place: Place, action: Act, repeat: bool) -> Vec<Effect> {
        match (place, action) {
            (Place::About(row), Act::Move(direction)) => {
                match step_in(&AboutRow::ALL, Some(row), direction) {
                    Some(row) => self.settings_screen.place = Place::About(row),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            (Place::About(AboutRow::LegalNotices), Act::Accept) => {
                self.open_text(Place::LegalNotices);
            }
            // They stay for the next time: only an update of the system changes them.
            (Place::About(AboutRow::Licences), Act::Accept) if self.components.is_empty() => {
                return vec![Effect::ReadComponents];
            }
            (Place::About(AboutRow::Licences), Act::Accept) => self.open_licences(),
            (Place::Licences(component), Act::Move(direction)) => {
                let components: Vec<_> = (0..self.components.len()).collect();
                match step_in(&components, Some(component), direction) {
                    Some(component) => self.settings_screen.place = Place::Licences(component),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            (Place::Licences(component), Act::Accept) => {
                self.open_text(Place::LicenceText(component));
                return vec![Effect::ReadLicence(component)];
            }
            (_, Act::Move(direction @ (Direction::Up | Direction::Down))) => {
                let forward = direction == Direction::Down;
                return match self.scroll_text(ScrollStep::Line, forward) {
                    Some(scroll) => vec![scroll],
                    None => self.boundary(Some(direction), repeat),
                };
            }
            (_, Act::Move(direction)) => return self.boundary(Some(direction), repeat),
            (_, Act::Accept) => {}
            (place, Act::Back) => {
                self.settings_screen.place = match place {
                    Place::LegalNotices => Place::About(AboutRow::LegalNotices),
                    Place::Licences(_) => Place::About(AboutRow::Licences),
                    Place::LicenceText(component) => Place::Licences(component),
                    _ => Place::Rows,
                };
                self.stop_repeat();
            }
        }
        Vec::new()
    }

    pub(super) fn about_accepts(place: Place) -> Accepts {
        match place {
            Place::About(row) => Accepts::About(row),
            Place::Licences(component) => Accepts::Licence(component),
            _ => Accepts::Nothing,
        }
    }

    fn open_text(&mut self, page: Place) {
        self.settings_screen.place = page;
        self.text_ends = TextEnds::OPENED;
        self.stop_repeat();
    }

    /// The list opens once its components are there, unless the player left.
    pub(super) fn open_licences(&mut self) {
        if self.in_settings_at(Place::About(AboutRow::Licences)) && !self.components.is_empty() {
            self.settings_screen.place = Place::Licences(0);
            self.stop_repeat();
        }
    }

    /// Scrolls the page of text; none at its end.
    pub(super) fn scroll_text(&self, step: ScrollStep, forward: bool) -> Option<Effect> {
        let stays = if forward {
            self.text_ends.end
        } else {
            self.text_ends.start
        };
        (!stays).then_some(Effect::ScrollText { step, forward })
    }

    /// The first component of the letter before or after, and this letter.
    pub(super) fn jump_in_licences(&mut self, from: usize, forward: bool) -> Option<String> {
        let letters = self.components.iter().map(|part| initial(&part.name));
        let (component, letter) = first_of_letter(letters, from, forward)?;
        self.settings_screen.place = Place::Licences(component);
        Some(letter)
    }

    /// The component focused in the list of the licences, with no menu over it.
    pub(super) fn licence_in_front(&self) -> Option<usize> {
        match self.settings_screen.place() {
            Place::Licences(component) if self.about_in_front() => Some(component),
            _ => None,
        }
    }

    /// Whether a page of text shows, with no menu over it.
    pub(super) fn text_in_front(&self) -> bool {
        self.about_in_front()
            && matches!(
                self.settings_screen.place(),
                Place::LegalNotices | Place::LicenceText(_)
            )
    }

    fn about_in_front(&self) -> bool {
        self.screen == Screen::SETTINGS && !self.system_layer_open()
    }

    fn in_settings_at(&self, place: Place) -> bool {
        self.about_in_front() && self.settings_screen.place() == place
    }
}
