//! What the view shows of the page that chooses the cover of a game
//! (`docs/design/content.md`, "Cover of a game").

use std::path::{Path, PathBuf};

use cxx_qt_lib::{QList, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{ShellController, local_url, maps, optional_index};
use crate::state::{ChoosableCover, GamePage, NoPictures, Shell};

#[derive(Clone, PartialEq)]
struct CoverView {
    cover: Option<PathBuf>,
    /// The name of a file of a drive.
    name: String,
    in_use: bool,
}

#[derive(Clone, PartialEq)]
pub struct CoverChoiceView {
    /// The place of the focus; none while the page is closed.
    focus: Option<usize>,
    covers: Vec<CoverView>,
    no_pictures: Option<NoPictures>,
}

impl CoverChoiceView {
    pub fn of(shell: &Shell) -> Self {
        let open = shell.options().and_then(|options| match options.page? {
            GamePage::Cover(focus) => Some((options.game, focus)),
            _ => None,
        });
        let covers = open.map_or_else(Vec::new, |(game, _)| {
            let in_use = shell.cover_in_use(game);
            let covers = shell.covers_to_choose(game).into_iter().enumerate();
            covers
                .map(|(place, cover)| CoverView {
                    cover: match cover {
                        ChoosableCover::Own(own) => own.map(Path::to_owned),
                        ChoosableCover::Chosen(cover) | ChoosableCover::OnDrive(cover) => {
                            Some(cover.to_owned())
                        }
                    },
                    name: match cover {
                        ChoosableCover::OnDrive(picture) => (picture.file_name())
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        _ => String::new(),
                    },
                    in_use: place == in_use,
                })
                .collect()
        });
        Self {
            focus: open.map(|(_, focus)| focus),
            covers,
            no_pictures: shell.no_pictures(),
        }
    }
}

impl ShellController {
    pub(crate) fn cover_choice_open(&self) -> bool {
        self.cover_choice_view().focus.is_some()
    }

    pub(crate) fn cover_choice_focus(&self) -> i32 {
        optional_index(self.cover_choice_view().focus)
    }

    pub(crate) fn covers_to_choose(&self) -> QList<QVariant> {
        maps(self.cover_choice_view().covers.iter().map(|cover| {
            let url = cover.cover.as_deref().map(local_url).unwrap_or_default();
            [
                ("cover", QVariant::from(&url)),
                ("name", QVariant::from(&QString::from(&cover.name))),
                ("inUse", QVariant::from(&cover.in_use)),
            ]
        }))
    }

    pub(crate) fn no_pictures(&self) -> ffi::NoPictures {
        match self.cover_choice_view().no_pictures {
            None => ffi::NoPictures::PicturesShow,
            Some(NoPictures::NoDrive) => ffi::NoPictures::NoPictureDrive,
            Some(NoPictures::NoneOnDrive) => ffi::NoPictures::NoneOnDrive,
        }
    }
}
