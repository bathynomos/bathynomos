//! The page that chooses the cover of a game (`docs/design/content.md`, "Cover of a game").

use std::path::{Path, PathBuf};

use bathynomos_games::GameId;

use super::home::step_in_grid;
use super::options::{GamePage, Options};
use super::{Act, Effect, NoticeKind, Screen, Shell, Subject};
use crate::cover_choice::{Command, LookId, Report};

#[derive(Debug, Clone, Default)]
pub(super) struct CoverChoice {
    /// The game whose page is open, and the drives whose pictures it shows.
    of: Option<(GameId, Vec<PathBuf>)>,
    look: LookId,
    /// Whether more pictures may come.
    is_looking: bool,
    pictures: Vec<PathBuf>,
}

#[cfg(test)]
impl CoverChoice {
    /// What a walk of the screens tells apart.
    pub(super) fn hash_pictures(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (self.is_looking, &self.pictures).hash(hasher);
    }
}

/// A cover that the page offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoosableCover<'a> {
    /// The one that the game came with, if any.
    Own(Option<&'a Path>),
    /// The one that the player chose before.
    Chosen(&'a Path),
    /// A picture of a drive.
    OnDrive(&'a Path),
}

/// Why the page has no picture to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPictures {
    NoDrive,
    NoneOnDrive,
}

impl Shell {
    /// The covers that the page offers, the one of the game first.
    pub fn covers_to_choose(&self, game: usize) -> Vec<ChoosableCover<'_>> {
        let Some(game) = self.library.get(game) else {
            return Vec::new();
        };
        let pictures = self.cover_choice.pictures.iter();
        std::iter::once(ChoosableCover::Own(game.cover.as_deref()))
            .chain(game.chosen_cover.as_deref().map(ChoosableCover::Chosen))
            .chain(pictures.map(|picture| ChoosableCover::OnDrive(picture)))
            .collect()
    }

    /// The place among them of the one in use.
    pub fn cover_in_use(&self, game: usize) -> usize {
        let game = self.library.get(game);
        usize::from(game.is_some_and(|game| game.chosen_cover.is_some()))
    }

    /// Why the open page has no picture of a drive, once it is known.
    pub fn no_pictures(&self) -> Option<NoPictures> {
        let choice = &self.cover_choice;
        let (_, mounts) = choice.of.as_ref()?;
        match choice.pictures.is_empty() && !choice.is_looking {
            true if mounts.is_empty() => Some(NoPictures::NoDrive),
            true => Some(NoPictures::NoneOnDrive),
            false => None,
        }
    }

    /// Looks for the pictures of the drives while the page is open, and again once these
    /// change.
    pub(super) fn follow_cover_choice(&mut self) -> Vec<Effect> {
        let options = self.options();
        let options = options.filter(|options| matches!(options.page, Some(GamePage::Cover(_))));
        let game = options.and_then(|options| self.id_of(options.game));
        let of = game.map(|game| (game, self.import.mounts()));
        if of != self.cover_choice.of {
            let look = LookId(self.cover_choice.look.0 + 1);
            let is_looking = of.as_ref().is_some_and(|(_, mounts)| !mounts.is_empty());
            let focused = self.focused_picture();
            let before = std::mem::take(&mut self.cover_choice);
            let is_same_game = before.of.map(|(game, _)| game) == game;
            let mut pictures = before.pictures;
            pictures.retain(|picture| {
                let mounts = of.iter().flat_map(|(_, mounts)| mounts);
                is_same_game && mounts.into_iter().any(|mount| picture.starts_with(mount))
            });
            self.cover_choice = CoverChoice {
                of: of.clone(),
                look,
                is_looking,
                pictures,
            };
            self.focus_picture(focused.as_deref());
            self.settle_cover_focus();
            return vec![Effect::Cover(match of {
                Some((game, mounts)) if is_looking => Command::Look { look, game, mounts },
                _ => Command::Stop,
            })];
        }
        self.settle_cover_focus();
        Vec::new()
    }

    fn focused_picture(&self) -> Option<PathBuf> {
        let options = self.options()?;
        let Some(GamePage::Cover(focus)) = options.page else {
            return None;
        };
        match self.covers_to_choose(options.game).get(focus) {
            Some(ChoosableCover::OnDrive(picture)) => Some(picture.to_path_buf()),
            _ => None,
        }
    }

    /// Follows a picture of a drive to its new place; the cover in use has the focus once the
    /// picture is gone.
    fn focus_picture(&mut self, picture: Option<&Path>) {
        let (Some(picture), Some(options)) = (picture, self.options()) else {
            return;
        };
        let covers = self.covers_to_choose(options.game);
        let place = covers
            .iter()
            .position(|cover| *cover == ChoosableCover::OnDrive(picture));
        let place = place.unwrap_or_else(|| self.cover_in_use(options.game));
        if let Some(options) = self.options_mut()
            && let Some(GamePage::Cover(focus)) = &mut options.page
        {
            *focus = place;
        }
    }

    /// The focus stays on a cover that is there.
    fn settle_cover_focus(&mut self) {
        let Some(options) = self.options() else {
            return;
        };
        let last = self.covers_to_choose(options.game).len().saturating_sub(1);
        if let Some(options) = self.options_mut()
            && let Some(GamePage::Cover(focus)) = &mut options.page
        {
            *focus = last.min(*focus);
        }
    }

    pub(super) fn cover_reported(&mut self, report: Report) -> Vec<Effect> {
        match report {
            Report::Found(look, pictures) if look == self.cover_choice.look => {
                let shown = &mut self.cover_choice.pictures;
                for picture in pictures {
                    if !shown.contains(&picture) {
                        shown.push(picture);
                    }
                }
            }
            Report::Looked(look) if look == self.cover_choice.look => {
                self.cover_choice.is_looking = false;
            }
            Report::Found(..) | Report::Looked(_) => {}
            Report::Chosen(id, changed) => {
                // It may have been removed meanwhile.
                let Some(game) = self.library.position(&id) else {
                    return Vec::new();
                };
                match changed {
                    Some(changed) => return self.add_game(*changed),
                    None => self.notify(NoticeKind::CoverNotChanged, Subject::Game(game)),
                }
            }
        }
        Vec::new()
    }

    pub(super) fn act_cover(
        &mut self,
        mut options: Options,
        focus: usize,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        options.page = match action {
            Act::Back => None,
            // The stage that says what is missing has one button at most.
            Act::Move(direction) if self.no_pictures().is_some() => {
                return self.boundary(Some(direction), repeat);
            }
            Act::Move(direction) => {
                let count = self.covers_to_choose(options.game).len();
                match step_in_grid(focus, count, self.home.columns.max(1), direction) {
                    Some(next) => Some(GamePage::Cover(next)),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            Act::Accept => {
                let in_use = self.cover_in_use(options.game);
                // The button of the stage gives the game its own cover back.
                let chosen = match self.no_pictures() {
                    Some(_) if in_use == 0 => return Vec::new(),
                    Some(_) => 0,
                    None => focus,
                };
                let covers = self.covers_to_choose(options.game);
                let picture = match covers.get(chosen) {
                    Some(ChoosableCover::OnDrive(picture)) => Some(picture.to_path_buf()),
                    _ => None,
                };
                if chosen != in_use
                    && let Some(game) = self.id_of(options.game)
                {
                    effects.push(Effect::Cover(Command::Choose { game, picture }));
                }
                None
            }
        };
        self.screen = Screen::home(Some(options));
        effects
    }
}
