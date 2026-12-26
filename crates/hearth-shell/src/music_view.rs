//! The part of the view that shows the app that goes on behind other programs
//! (`docs/design/navigation.md`, "Quick access").

use cxx_qt_lib::QString;

use crate::controller::ShellController;
use crate::covers;
use crate::state::Shell;

#[derive(Clone, PartialEq)]
pub struct MusicView {
    /// -1 without one.
    app: i32,
    playing: bool,
    held: bool,
    title: String,
    artist: String,
    cover: String,
    level: i32,
}

impl MusicView {
    pub fn of(shell: &Shell) -> Self {
        let level = i32::from(shell.preferences().music_level);
        let Some(music) = shell.music() else {
            return Self {
                app: -1,
                playing: false,
                held: false,
                title: String::new(),
                artist: String::new(),
                cover: String::new(),
                level,
            };
        };
        let status = music.status;
        Self {
            app: i32::try_from(music.game).unwrap_or(-1),
            playing: music.playing,
            held: music.held,
            title: status.title.clone(),
            artist: status.artist.clone(),
            cover: if status.cover_revision == 0 {
                String::new()
            } else {
                covers::of_music(status.cover_revision)
            },
            level,
        }
    }

    /// This view as it follows `before`: quick access keeps what it shows while it
    /// fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.app < 0 {
            self.title.clone_from(&before.title);
            self.artist.clone_from(&before.artist);
            self.cover.clone_from(&before.cover);
        }
        self
    }
}

impl ShellController {
    pub(crate) fn music_app(&self) -> i32 {
        self.music_view().app
    }

    pub(crate) fn music_playing(&self) -> bool {
        self.music_view().playing
    }

    pub(crate) fn music_held(&self) -> bool {
        self.music_view().held
    }

    pub(crate) fn music_title(&self) -> QString {
        QString::from(self.music_view().title.as_str())
    }

    pub(crate) fn music_artist(&self) -> QString {
        QString::from(self.music_view().artist.as_str())
    }

    pub(crate) fn music_cover(&self) -> QString {
        QString::from(self.music_view().cover.as_str())
    }

    pub(crate) fn music_level(&self) -> i32 {
        self.music_view().level
    }
}
