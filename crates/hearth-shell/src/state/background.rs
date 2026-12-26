//! An app that goes on behind other programs, for its music
//! (`docs/design/lifecycle.md`, "Music behind a game").
//!
//! At most two programs are open: one such app, and one of any other kind. That of
//! [`Shell::session`] is in front, launching or, on home, the one that is not such an
//! app; the other is [`Beside`].

use std::mem;

use hearth_games::{Exit, MediaOrder, MediaState, MediaStatus};

use super::levels;
use super::notices::{NoticeKind, Subject};
use super::program_keyboard::ProgramKeyboard;
use super::{AfterStop, Confirm, Direction, Discs, Effect, Input, Saves, Screen, Session, Shell};

/// An app behind that plays nothing for this long is frozen.
pub const QUIET_MS: u64 = 30_000;
/// Music that plays holds back the sleep for this long after the last press.
const HOLDS_SLEEP_MS: u64 = 4 * 60 * 60 * 1000;

/// What the shell keeps of the program that is not [`Shell::session`].
#[derive(Debug, Clone, Default)]
pub(super) struct Beside {
    pub(super) session: Option<Session>,
    saves: Saves,
    discs: Option<Discs>,
    keyboard: ProgramKeyboard,
}

impl Beside {
    /// Whether it is that of the unit `instance`.
    pub(super) fn is(&self, instance: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.instance.as_deref() == Some(instance))
    }
}

/// The app that goes on behind other programs, as it was last told and as it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Background {
    pub(super) media: MediaStatus,
    /// Whether its unit is frozen.
    pub(super) paused: bool,
    /// Whether it takes its window to be on the screen.
    pub(super) in_front: bool,
    /// Whether one of its streams runs.
    pub(super) heard: bool,
    /// Since when it goes on behind and plays nothing.
    quiet_since_ms: Option<u64>,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            media: MediaStatus::default(),
            paused: false,
            in_front: true,
            heard: false,
            quiet_since_ms: None,
        }
    }
}

impl Background {
    fn plays(&self) -> bool {
        !self.paused && self.media.state == MediaState::Playing
    }

    /// Pauses its music, then its unit.
    fn silence(&self) -> Vec<Effect> {
        if self.paused {
            return Vec::new();
        }
        let mut effects = self.pause_music();
        effects.push(Effect::Background(Box::new(Effect::PauseGame)));
        effects
    }

    fn pause_music(&self) -> Vec<Effect> {
        if self.plays() {
            vec![Effect::Media(MediaOrder::Pause)]
        } else {
            Vec::new()
        }
    }

    fn told(&mut self, effect: &Effect) {
        match effect {
            Effect::Background(effect) if **effect == Effect::PauseGame => self.paused = true,
            Effect::Background(effect) if **effect == Effect::ResumeGame => self.paused = false,
            Effect::InFront(in_front) => self.in_front = *in_front,
            _ => {}
        }
    }
}

/// The app whose level the sound server keeps, in percent.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MusicSound {
    pub unit: String,
    pub level: u8,
}

/// The app behind, for quick access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Music<'a> {
    pub game: usize,
    pub status: &'a MediaStatus,
    pub playing: bool,
    /// Whether it stays paused for a film.
    pub held: bool,
}

impl Shell {
    /// The programs that have a unit: the one that an app goes on behind first.
    pub(super) fn units(&self) -> impl Iterator<Item = &Session> {
        let app_first = self.is_session(true);
        let (first, second) = (&self.session, &self.beside.session);
        let (first, second) = if app_first {
            (second, first)
        } else {
            (first, second)
        };
        first.iter().chain(second)
    }

    pub(super) fn units_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        let app_first = self.is_session(true);
        let (first, second) = (&mut self.session, &mut self.beside.session);
        let (first, second) = if app_first {
            (second, first)
        } else {
            (first, second)
        };
        first.iter_mut().chain(second)
    }

    pub(super) fn unit_of(&self, game: usize) -> Option<&Session> {
        self.units().find(|session| session.game == game)
    }

    /// Whether A resumes `game`: it runs or is paused, has a toplevel to show
    /// and is not being closed.
    pub fn is_suspended(&self, game: usize) -> bool {
        self.unit_of(game)
            .is_some_and(|session| self.can_be_resumed(session))
    }

    pub(super) fn can_be_resumed(&self, session: &Session) -> bool {
        session.stopping.is_none() && self.is_mapped(session)
    }

    fn is_mapped(&self, session: &Session) -> bool {
        let instance = session.instance.as_ref();
        instance.is_some_and(|instance| self.mapped.contains(instance))
    }

    /// Whether [`Shell::session`] is for the app that goes on behind other
    /// programs (`background`), or for a program of the other kind; also while
    /// there is none of that kind.
    pub(super) fn is_session(&self, background: bool) -> bool {
        match (&self.session, &self.beside.session) {
            (Some(session), _) => session.background == background,
            (None, Some(beside)) => beside.background != background,
            (None, None) => !background,
        }
    }

    /// Whether `game` goes on behind other programs, once open.
    pub(super) fn goes_behind(&self, game: usize) -> bool {
        match self.unit_of(game) {
            Some(session) => session.background,
            None => self.library.get(game).is_some_and(|game| game.background),
        }
    }

    /// Has [`Shell::session`] be for a program of this kind.
    pub(super) fn turn_to(&mut self, background: bool) {
        if !self.is_session(background) {
            self.swap_programs();
        }
    }

    fn swap_programs(&mut self) {
        let beside = &mut self.beside;
        mem::swap(&mut self.session, &mut beside.session);
        mem::swap(&mut self.saves, &mut beside.saves);
        mem::swap(&mut self.discs, &mut beside.discs);
        self.program_keyboard.exchange(&mut beside.keyboard);
    }

    /// On home, the app is the program beside.
    pub(super) fn settle_programs(&mut self) {
        if !self.screen.shows_the_game() && self.current_launch().is_none() {
            self.turn_to(false);
        }
    }

    /// The app that goes on behind other programs, while another place shows.
    pub fn music(&self) -> Option<Music<'_>> {
        let session = self.beside.session.as_ref()?;
        (session.background && self.can_be_resumed(session)).then_some(Music {
            game: session.game,
            status: &self.app.media,
            playing: self.app.plays(),
            held: self.film_plays(),
        })
    }

    /// The programs that a dialog asks to close, the one that an app goes on behind
    /// first.
    pub fn closed_by(&self, confirm: Confirm) -> Vec<usize> {
        let everything = match confirm {
            Confirm::SwitchProfile { .. } => true,
            Confirm::Switch { .. } => self.changes_player(),
            _ => false,
        };
        let in_front = self.session_game();
        self.units()
            .filter(|session| match confirm {
                _ if everything => session.stopping.is_none(),
                Confirm::Switch { .. } | Confirm::Close => in_front == Some(session.game),
                Confirm::CloseMusic => in_front != Some(session.game),
                _ => false,
            })
            .map(|session| session.game)
            .collect()
    }

    /// Whether "Who's playing?" was answered with another player.
    pub(super) fn changes_player(&self) -> bool {
        self.who_plays
            .is_some_and(|who| Some(who.profile) != self.profiles.next())
    }

    /// The program open that A on `game` resumes, or asks to close first.
    pub(super) fn closed_for(&self, game: usize) -> Option<usize> {
        if self.is_suspended(game) {
            Some(game)
        } else if self.goes_behind(game) {
            None
        } else {
            self.suspended_game()
        }
    }

    pub(super) fn media_said(&mut self, status: MediaStatus) {
        self.app.media = status;
    }

    pub(super) fn music_heard(&mut self, heard: bool) {
        self.app.heard = heard;
    }

    /// The app is frozen instead.
    pub(super) fn stays_in_front(&mut self) -> Vec<Effect> {
        self.app.in_front = true;
        if self.beside.session.as_ref().is_some_and(Session::goes_on) {
            self.app.silence()
        } else {
            Vec::new()
        }
    }

    /// What brings the program in front back to work, once it shows.
    pub(super) fn front_effects(&self) -> Vec<Effect> {
        let Some(session) = self.session.as_ref().filter(|session| session.background) else {
            return vec![Effect::ResumeGame];
        };
        let resume = self
            .app
            .paused
            .then(|| session.addressed(Effect::ResumeGame));
        let in_front = (!self.app.in_front).then_some(Effect::InFront(true));
        resume.into_iter().chain(in_front).collect()
    }

    /// The program in front gives way to home: it pauses, unless it is an app
    /// that plays, which is told that its window leaves.
    pub(super) fn leave_front(&mut self) -> Vec<Effect> {
        let is_app = self.session.as_ref().is_some_and(|open| open.background);
        if !is_app || !self.app.media.controllable {
            return self.pause();
        }
        let shown = self.shown_instance();
        let awaited = self
            .awaited
            .as_mut()
            .filter(|awaited| awaited.foreground == shown && !awaited.effects.is_empty());
        if let Some(awaited) = awaited {
            // It was not told yet that it is in front.
            awaited.effects.clear();
            self.resume_due = false;
            return Vec::new();
        }
        let mut effects = vec![Effect::InFront(false)];
        if self.resume_due || !self.app.plays() {
            effects.extend(self.pause());
        }
        effects
    }

    /// Before the console sleeps, music pauses: it does not start again by
    /// itself.
    pub(super) fn hush_music(&self) -> Vec<Effect> {
        if self.session.as_ref().is_some_and(|open| open.background) {
            self.app.pause_music()
        } else {
            Vec::new()
        }
    }

    /// Freezes the app behind.
    pub(super) fn pause_behind(&self) -> Vec<Effect> {
        let behind = self.beside.session.as_ref();
        if behind.is_some_and(|session| session.background && session.goes_on()) {
            self.app.silence()
        } else {
            Vec::new()
        }
    }

    /// Follows what the other inputs did to the app: its music gives way to a
    /// film, and it is frozen once it has played nothing for a while.
    pub(super) fn follow_background(&mut self, effects: &mut Vec<Effect>) {
        for effect in &*effects {
            self.app.told(effect);
        }
        let behind = self.beside.session.as_ref();
        let behind = behind.is_some_and(|session| session.background && session.goes_on());
        let quiet = !(self.app.plays() && self.app.heard);
        if behind && !self.app.paused && quiet {
            self.app.quiet_since_ms.get_or_insert(self.now_ms);
        } else {
            self.app.quiet_since_ms = None;
        }
        let long_quiet = self
            .background_deadline_ms()
            .is_some_and(|at| self.now_ms >= at);
        if long_quiet || behind && self.app.plays() && self.film_plays() {
            let silence = self.app.silence();
            for effect in &silence {
                self.app.told(effect);
            }
            self.app.quiet_since_ms = None;
            effects.extend(silence);
        }
        let app = self.units().find(|session| session.background);
        let sound = app
            .and_then(|session| session.instance.clone())
            .map(|unit| MusicSound {
                unit,
                level: self.preferences.music_level,
            });
        if self.music_sound != sound {
            self.music_sound.clone_from(&sound);
            effects.push(Effect::FollowMusic(sound));
        }
    }

    /// When the app behind is frozen, unless it plays before.
    pub(super) fn background_deadline_ms(&self) -> Option<u64> {
        Some(self.app.quiet_since_ms? + QUIET_MS)
    }

    fn music_is_heard(&self) -> bool {
        self.app.plays() && self.app.heard
    }

    /// Whether music keeps the console awake.
    pub(super) fn music_holds_sleep(&self) -> bool {
        self.music_sleep_ms().is_some_and(|at| self.now_ms < at)
    }

    /// When music no longer keeps the console awake.
    pub(super) fn music_sleep_ms(&self) -> Option<u64> {
        let since_ms = self.idle.since_ms().filter(|_| self.music_is_heard())?;
        Some(since_ms + HOLDS_SLEEP_MS)
    }

    /// The sleep has its whole delay once the music stops.
    pub(super) fn follow_music_sleep(&mut self) {
        let heard = self.music_is_heard();
        if mem::replace(&mut self.music_was_heard, heard) && !heard {
            self.idle.restart_sleep(self.now_ms);
        }
    }

    /// Tells that the app behind ended, once the player is home.
    pub(super) fn tell_music_over(&mut self) {
        let at_home = matches!(self.screen, Screen::Home { .. });
        if let Some((kind, game)) = self.music_over.take_if(|_| at_home) {
            self.notify(kind, Subject::Game(game));
        }
    }

    /// Has the app do something about its music, awake for it but without the
    /// controllers.
    fn order_music(&mut self, order: MediaOrder) -> Vec<Effect> {
        self.app.quiet_since_ms = None;
        let app = &self.app;
        let behind = app.in_front.then_some(Effect::InFront(false));
        let resume = app
            .paused
            .then(|| Effect::Background(Box::new(Effect::ResumeGame)));
        let mut effects: Vec<_> = behind.into_iter().chain(resume).collect();
        effects.push(Effect::Media(order));
        effects
    }

    /// A on the row of what plays.
    pub(super) fn toggle_music(&mut self) -> Vec<Effect> {
        match self.music() {
            Some(Music { held: true, .. }) | None => self.boundary(None, false),
            Some(Music { playing: true, .. }) => vec![Effect::Media(MediaOrder::Pause)],
            Some(_) => self.order_music(MediaOrder::Play),
        }
    }

    /// Left or right on that row: one press changes one song.
    pub(super) fn change_song(&mut self, direction: Direction, repeat: bool) -> Vec<Effect> {
        if self.music().is_none_or(|music| music.held) {
            return self.boundary(Some(direction), repeat);
        }
        self.stop_repeat();
        self.order_music(if direction == Direction::Right {
            MediaOrder::Next
        } else {
            MediaOrder::Previous
        })
    }

    pub(super) fn adjust_music_level(&mut self, direction: Direction, repeat: bool) -> Vec<Effect> {
        let level = &mut self.preferences.music_level;
        match levels::step_music(*level, direction == Direction::Right) {
            Some(next) => {
                *level = next;
                vec![Effect::StoreSettings]
            }
            None => self.boundary(Some(direction), repeat),
        }
    }

    /// The player closes the app behind; the layers over home, and quick access
    /// with them, stay as they are.
    pub(super) fn close_music(&mut self) -> Vec<Effect> {
        let behind = self.beside.session.as_mut();
        let close = behind.and_then(Session::close).into_iter().collect();
        if let Screen::Home { .. } = self.screen {
            self.screen = Screen::HOME;
        } else {
            self.dismiss_dialog();
        }
        self.forget_gone_entry();
        close
    }

    pub(super) fn background_reported(&mut self, report: Input) -> Vec<Effect> {
        match report {
            Input::Recovered(recovered) => {
                self.recovered_app = recovered;
                Vec::new()
            }
            // The controllers vibrate for another program.
            Input::GameFrozen if !self.is_session(true) => Vec::new(),
            report if report.is_about_a_unit() => self.unit_reported(report, true),
            report => self.take_in(report),
        }
    }

    pub(super) fn unit_reported(&mut self, report: Input, background: bool) -> Vec<Effect> {
        if self.is_session(background) {
            self.take_in(report)
        } else {
            self.beside_reported(report, background)
        }
    }

    /// What became of the program that is not in front: the screen stays as it
    /// is.
    fn beside_reported(&mut self, report: Input, background: bool) -> Vec<Effect> {
        match report {
            Input::GameExited(exit) => self.beside_ended(Some(exit), background),
            Input::GameLost => self.beside_ended(None, background),
            // The player gave it up.
            Input::GameStartFailed(_) => {
                self.beside.session = None;
                self.change_profile()
            }
            Input::GameEffectFailed => self.beside_failed(NoticeKind::Unresponsive),
            Input::GameStopFailed => self.beside_stop_failed(),
            Input::GameEnding => {
                let found = if background {
                    &mut self.recovered_app
                } else {
                    &mut self.recovered
                };
                if let Some(session) = &mut self.beside.session {
                    session.ending = true;
                } else if let Some(found) = found {
                    found.ending = true;
                }
                Vec::new()
            }
            report => {
                self.swap_programs();
                let effects = self.take_in(report);
                self.swap_programs();
                effects
            }
        }
    }

    fn beside_ended(&mut self, exit: Option<Exit>, background: bool) -> Vec<Effect> {
        self.swap_programs();
        let ended = self.end_session(exit);
        self.swap_programs();
        let Some((session, notice)) = ended else {
            self.drop_recovered(background);
            return Vec::new();
        };
        if session.background {
            let by_itself = session.stopping.is_none() || session.stop_at.is_some();
            self.music_over = notice
                .or(by_itself.then_some(NoticeKind::MusicStopped))
                .map(|kind| (kind, session.game));
        } else if let Some(kind) = notice {
            self.notify(kind, Subject::Game(session.game));
        }
        self.close_dialogs_beside();
        self.change_profile()
    }

    /// The program that is not in front can no longer be used, and is stopped.
    pub(super) fn beside_failed(&mut self, notice: NoticeKind) -> Vec<Effect> {
        let Some(session) = &mut self.beside.session else {
            return Vec::new();
        };
        let stop = session.fail(notice, self.now_ms);
        self.close_dialogs_beside();
        stop.into_iter().collect()
    }

    /// The window of the program that is not in front closed.
    pub(super) fn beside_gone(&mut self, stop_at: u64) {
        let Some(session) = &mut self.beside.session else {
            return;
        };
        if session.stopping.is_none() {
            session.stopping = Some(AfterStop::Home);
            session.stop_at = Some(stop_at);
            self.close_dialogs_beside();
        }
    }

    /// The app has nothing to lose, and is killed.
    fn beside_stop_failed(&mut self) -> Vec<Effect> {
        let Some(session) = &self.beside.session else {
            return Vec::new();
        };
        if !self.is_resumable(session) {
            return vec![session.addressed(Effect::KillGame)];
        }
        let game = session.game;
        if let Some(session) = &mut self.beside.session {
            session.stopping = None;
        }
        self.profiles.drop_choice();
        if self.session.is_none() && self.current_launch().is_some() {
            self.leave_launch();
        }
        self.notify(NoticeKind::CloseFailed, Subject::Game(game));
        vec![Effect::PauseGame]
    }

    /// Whether a program whose stop failed can be suspended again: a game that
    /// has shown and did not fail.
    pub(super) fn is_resumable(&self, session: &Session) -> bool {
        !session.background
            && self.is_mapped(session)
            && session.launched
            && session.failed.is_none()
    }

    /// The program that a previous shell left ended before it was adopted.
    pub(super) fn drop_recovered(&mut self, background: bool) {
        let (ended, other) = if background {
            (&mut self.recovered_app, &self.recovered)
        } else {
            (&mut self.recovered, &self.recovered_app)
        };
        if ended.take().is_some() {
            self.recovering = other.is_some();
        }
    }

    /// Closes the dialogs that ask to close the program that is not in front, once
    /// it is closing or closed.
    fn close_dialogs_beside(&mut self) {
        let nothing_left = self.open_game().is_none();
        self.close_dialogs(|confirm| match confirm {
            Confirm::CloseMusic => true,
            Confirm::Switch { .. } | Confirm::SwitchProfile { .. } => nothing_left,
            _ => false,
        });
        self.forget_gone_entry();
    }
}
