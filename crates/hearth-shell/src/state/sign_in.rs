//! Signing in to a store: a page of the web, in front of that of the store until it ends or the
//! player leaves it (`docs/design/content.md`, "Signing in to a store").

use hearth_games::GameId;
use hearth_library::{Game, Hold, InStore, Need, TransferId};
use hearth_web::{Failure, Outcome};

use super::{
    AfterStop, CLOSING_WAIT_MS, Confirm, Dialog, Effect, GONE_GRACE_MS, Program, Screen, Session,
    Shell, Sleep, StoreNotice,
};

/// What the store of a page that signs in shows meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignInStep {
    /// Its page opens, once what is open has ended.
    Opening,
    /// The page has ended, or is about to, and the store checks what it gave.
    Checking,
}

impl Program {
    /// The store whose page it is.
    fn page(self) -> Option<GameId> {
        match self {
            Self::Page(store) => Some(store),
            Self::Game(_) | Self::Installer(_) => None,
        }
    }
}

impl Session {
    /// Its window went before the player left it: its end is still to come, with what it tells.
    fn closed_by_itself(&self) -> bool {
        self.stop_at.is_some() || self.failed.is_some()
    }
}

impl Shell {
    /// The store whose page to sign in is in front, under quick access or not.
    pub fn signing_in_to(&self) -> Option<&Game> {
        let store = self.session_page().filter(|_| self.sign_in_is_shown())?;
        self.library.store(&store)
    }

    pub(super) fn sign_in_is_shown(&self) -> bool {
        self.session_page().is_some() && self.screen.shows_the_game()
    }

    pub(super) fn session_page(&self) -> Option<GameId> {
        self.session.as_ref()?.program.page()
    }

    /// How far signing in to the store `id` is, while it is under way behind its page.
    pub(super) fn sign_in_step(&self, id: &GameId) -> Option<SignInStep> {
        let page = Program::Page(*id);
        let step = self
            .session
            .as_ref()
            .and_then(|session| match session.stopping {
                None if session.program == page && session.launched => Some(SignInStep::Checking),
                None if session.program == page => Some(SignInStep::Opening),
                Some(_) if session.program == page && session.closed_by_itself() => {
                    Some(SignInStep::Checking)
                }
                Some(AfterStop::Start { program, .. }) if program == page => {
                    Some(SignInStep::Opening)
                }
                _ => None,
            });
        step.or_else(|| self.sign_in_is_checked(id).then_some(SignInStep::Checking))
    }

    /// Whether the player still looks at the page of the store `id`.
    fn is_at_store(&self, id: &GameId) -> bool {
        self.add_open()
            && self.store_is_shown()
            && self.store().is_some_and(|store| store.id == *id)
            && self.sleep != Sleep::Asleep
    }

    pub(super) fn ask_to_sign_in(&mut self) {
        self.screen = Screen::Add {
            dialog: Some(Dialog::new(Confirm::SignIn)),
        };
    }

    /// A transfer waits for the player to sign in to its store, whose page then takes the place
    /// of the list; false for any other, and without a network.
    pub(super) fn open_store_of(&mut self, id: TransferId) -> bool {
        let transfer = self.transfers.get(id).map(|entry| &entry.transfer);
        let store = transfer
            .filter(|transfer| transfer.hold == Some(Hold::Needs(Need::SignIn)))
            .and_then(InStore::of)
            .map(|game| GameId::of_recipe(&game.store))
            .filter(|store| self.connected() && self.library.store(store).is_some());
        let Some(store) = store else {
            return false;
        };
        self.close_transfers();
        self.open_store(store);
        true
    }

    /// The player confirmed: the page opens, once what is open has ended.
    pub(super) fn sign_in(&mut self) -> Vec<Effect> {
        self.screen = Screen::Add { dialog: None };
        let Some(store) = self.store().map(|store| store.id) else {
            return Vec::new();
        };
        let Some(session) = &mut self.session else {
            return self.begin_page(store);
        };
        let closing = session.stopping.replace(AfterStop::Start {
            program: Program::Page(store),
            by: self.now_ms + CLOSING_WAIT_MS,
        });
        match closing {
            Some(_) => Vec::new(),
            None => vec![Effect::StopGame],
        }
    }

    /// Nothing opens over what the player went to meanwhile.
    pub(super) fn begin_page(&mut self, store: GameId) -> Vec<Effect> {
        if !self.is_at_store(&store) {
            return Vec::new();
        }
        self.session = Some(Session::new(Program::Page(store), None));
        vec![Effect::OpenPage(store)]
    }

    /// The page does not open over what the player went to meanwhile.
    pub(super) fn follow_page(&mut self) -> Option<Effect> {
        let session = self.session.as_ref()?;
        let store = match (session.stopping, session.program) {
            (Some(AfterStop::Start { program, .. }), _) => program.page()?,
            (None, program) if !session.launched => program.page()?,
            _ => return None,
        };
        if self.is_at_store(&store) {
            return None;
        }
        self.give_up_page()
    }

    /// The page that opens is not wanted any more.
    pub(super) fn give_up_page(&mut self) -> Option<Effect> {
        let stopping = &mut self.session.as_mut()?.stopping;
        match stopping.replace(AfterStop::Home) {
            Some(_) => None,
            None => Some(Effect::StopGame),
        }
    }

    /// The page has its window.
    pub(super) fn page_opened(&mut self) -> Vec<Effect> {
        let instance = self.shown_instance();
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        let Some(instance) = instance.filter(|_| session.stopping.is_none()) else {
            return Vec::new();
        };
        session.launched = true;
        self.bring_forward(instance)
    }

    /// The player leaves the page for `to`, behind which it ends.
    pub(super) fn leave_page(&mut self, to: Screen) -> Vec<Effect> {
        let mut effects = self.pause();
        self.screen = to;
        self.menu_until = self.menu_mapped.then_some(None);
        if let Some(session) = &mut self.session {
            session.stopping = Some(AfterStop::Home);
        }
        effects.extend(self.show_home(vec![Effect::StopGame]));
        effects
    }

    /// The window of the page went, before the page tells its end.
    pub(super) fn page_gone(&mut self) {
        let stop_at = self.now_ms + GONE_GRACE_MS;
        if let Some(session) = &mut self.session
            && session.stopping.is_none()
        {
            session.stopping = Some(AfterStop::Home);
            session.stop_at = Some(stop_at);
            self.leave_game(false);
        }
    }

    /// The page ended, with nothing if its window was closed.
    pub(super) fn page_ended(&mut self, outcome: Option<Outcome>) -> Vec<Effect> {
        let Some(store) = self.session_page() else {
            return Vec::new();
        };
        let Some(session) = self.session.take() else {
            return Vec::new();
        };
        self.leave_game(false);
        let mut effects = Vec::new();
        match outcome {
            _ if session.failed.is_some() => self.tell_not_signed_in(&store),
            _ if session.stopping.is_some() && !session.closed_by_itself() => {}
            Some(Outcome::Answer(code)) => effects.extend(self.send_code(&store, code)),
            Some(Outcome::Failed(Failure::Unreachable)) => {
                self.tell_of_store(&store, StoreNotice::NoAnswer);
            }
            Some(Outcome::Failed(Failure::Unexpected)) => self.tell_not_signed_in(&store),
            None => {}
        }
        effects.extend(self.follow_stop(session.stopping));
        effects
    }

    pub(super) fn tell_not_signed_in(&mut self, store: &GameId) {
        self.tell_of_store(store, StoreNotice::NotSignedIn);
    }
}
