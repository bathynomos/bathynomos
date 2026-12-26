//! The games that run on a computer: what their start asks first, and how they
//! end (`docs/design/content.md`, "Starting a game of a computer").

use hearth_games::ComputerExit;
use hearth_library::PairedComputer;

use super::{
    AfterStop, Confirm, Dialog, Effect, Launch, MenuOver, NoticeKind, SPINNER_AFTER_MS, Screen,
    Shell, Spinner, Subject,
};
use crate::computers::{ComputerFailure, StartFailure, StartStep};

/// What stands between a launch and its engine, while its dialog shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct StartHold {
    launch: Launch,
    /// The title of the game open on the computer, when it is known.
    other: Option<String>,
}

/// Why a computer does not show a game, which its dialog tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    Unreachable,
    /// It no longer knows the console.
    NotPaired,
    CannotShow,
}

impl Shell {
    /// The computer that runs `game`; none for a game of the console.
    pub fn computer_of(&self, game: usize) -> Option<&PairedComputer> {
        self.paired_computer(self.library.get(game)?.computer?)
    }

    pub(super) fn runs_on_computer(&self, game: usize) -> bool {
        self.library
            .get(game)
            .is_some_and(|game| game.computer.is_some())
    }

    /// Whether its computer said that it no longer offers `game`.
    pub fn no_longer_offered(&self, game: usize) -> bool {
        self.library
            .get(game)
            .is_some_and(|game| self.not_offered.contains(&game.id))
    }

    /// The title of the game open on the computer, which the start of another
    /// asks to close.
    pub fn other_game_there(&self) -> Option<&str> {
        self.start_hold.as_ref()?.other.as_deref()
    }

    pub(super) fn computer_start(&mut self, step: StartStep) -> Vec<Effect> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let (game, given_up) = (session.game, session.stopping.is_some());
        match step {
            StartStep::Failed(failure) if !given_up => {
                self.session = None;
                self.go_on_launching();
                if self.is_launching(game) {
                    self.leave_launch();
                }
                self.start_refused(game, failure);
            }
            StartStep::Failed(_) => return self.start_failed(None),
            _ if given_up => {}
            StartStep::Asking => self.go_on_launching(),
            StartStep::Waking { .. } => self.hold_start(Confirm::WakingComputer, None),
            StartStep::OtherOpen { title } => self.hold_start(Confirm::CloseThere, title),
        }
        Vec::new()
    }

    /// The dialog takes the place of the launch, over the screen that launched
    /// the game.
    fn hold_start(&mut self, confirm: Confirm, other: Option<String>) {
        let held = self.start_hold.take().map(|hold| hold.launch);
        let Some(launch) = self.current_launch().or(held) else {
            return;
        };
        // HOME, pressed before, does not count for what the player answers now.
        let launch = Launch {
            behind_home: false,
            ..launch
        };
        self.start_hold = Some(StartHold { launch, other });
        self.show_over_home(confirm);
    }

    fn show_over_home(&mut self, confirm: Confirm) {
        let dialog = Some(Dialog::new(confirm));
        match &mut self.screen {
            Screen::QuickAccess { over, .. } => {
                *over = MenuOver::Home {
                    options: None,
                    dialog,
                };
            }
            current => {
                *current = Screen::Home {
                    options: None,
                    dialog,
                };
            }
        }
    }

    /// The launch shows again in place of its dialog, with its spinner at once.
    pub(super) fn go_on_launching(&mut self) {
        let Some(StartHold { launch, .. }) = self.start_hold.take() else {
            return;
        };
        self.show_launch(Launch {
            spinner: Spinner::Waiting { at: self.now_ms },
            ..launch
        });
    }

    fn show_launch(&mut self, launch: Launch) {
        match &mut self.screen {
            Screen::QuickAccess { over, .. } => *over = MenuOver::Launching(launch),
            current => *current = Screen::Launching(launch),
        }
    }

    /// The player accepts that the game open on the computer closes.
    pub(super) fn close_there(&mut self) -> Vec<Effect> {
        self.go_on_launching();
        vec![Effect::CloseOtherGame]
    }

    /// The start is given up with its dialog, whatever closed it.
    pub(super) fn follow_start(&mut self) -> Option<Effect> {
        let shown = match self.screen {
            Screen::Home { dialog, .. }
            | Screen::QuickAccess {
                over: MenuOver::Home { dialog, .. },
                ..
            } => dialog.is_some_and(|dialog| dialog.confirm.holds_start()),
            _ => false,
        };
        if shown {
            return None;
        }
        self.start_hold.take()?;
        self.session.as_mut()?.stopping = Some(AfterStop::Home);
        Some(Effect::StopGame)
    }

    fn start_refused(&mut self, game: usize, failure: StartFailure) {
        let refusal = match failure {
            StartFailure::Computer(ComputerFailure::Unreachable) => Refusal::Unreachable,
            StartFailure::Computer(ComputerFailure::NotPaired) => Refusal::NotPaired,
            StartFailure::CannotShow => Refusal::CannotShow,
            StartFailure::Computer(ComputerFailure::Other) => {
                return self.notify(NoticeKind::StartFailed, Subject::Game(game));
            }
            StartFailure::NotOffered => {
                if let Some(game) = self.library.get(game) {
                    self.not_offered.insert(game.id);
                }
                return self.notify(NoticeKind::NotOffered, Subject::Game(game));
            }
        };
        self.refuse(game, refusal);
    }

    /// Tells over home why the computer does not show `game`; a player who went
    /// elsewhere has a notice.
    fn refuse(&mut self, game: usize, refusal: Refusal) {
        let computer = self.library.get(game).and_then(|game| game.computer);
        if let Some(computer) = computer.filter(|_| refusal == Refusal::NotPaired) {
            self.computers.is_a_stranger(computer);
        }
        if matches!(
            self.screen,
            Screen::Home { .. }
                | Screen::QuickAccess {
                    over: MenuOver::Home { .. },
                    ..
                }
        ) {
            self.show_over_home(Confirm::StartRefused { game, refusal });
        } else {
            self.notify(NoticeKind::StartFailed, Subject::Game(game));
        }
    }

    /// "Try again", or "Pair again", on the dialog of a start refused.
    pub(super) fn retry_start(&mut self, game: usize, refusal: Refusal) -> Vec<Effect> {
        self.dismiss_dialog();
        let computer = self.library.get(game).and_then(|game| game.computer);
        match (refusal, computer) {
            (Refusal::NotPaired, Some(computer)) => self.pair_again(computer),
            _ => self.play(game),
        }
    }

    /// The engine of `game` ended by itself, because the computer does not show the
    /// game that starts or that the player returns to. None for any other end.
    pub(super) fn refused_there(&mut self, game: usize, exit: ComputerExit) -> Option<Vec<Effect>> {
        let refusal = match exit {
            ComputerExit::Unreachable => Refusal::Unreachable,
            ComputerExit::NotPaired => Refusal::NotPaired,
            ComputerExit::CannotShow => Refusal::CannotShow,
            // The start asks about the other game.
            ComputerExit::OtherOpen => {
                self.show_launch(Launch {
                    game,
                    spinner: Spinner::Waiting {
                        at: self.now_ms + SPINNER_AFTER_MS,
                    },
                    behind_home: false,
                });
                return Some(self.begin(game));
            }
            ComputerExit::ConnectionLost | ComputerExit::ClosedThere => return None,
        };
        self.refuse(game, refusal);
        Some(self.change_profile())
    }

    /// Tells once on a console that the game left for home goes on where it runs.
    pub(super) fn tell_left_running(&mut self) -> Option<Effect> {
        let game = self
            .session_game()
            .filter(|&it| self.runs_on_computer(it))?;
        if std::mem::replace(&mut self.preferences.knows_games_stay_open, true) {
            return None;
        }
        self.notify(NoticeKind::StaysOpen, Subject::Game(game));
        Some(Effect::StoreSettings)
    }
}
