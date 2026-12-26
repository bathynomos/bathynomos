//! The part of the view that shows the computers whose games are played here
//! (`docs/design/content.md`, "Games of a computer").

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QUrl, QVariant};
use hearth_library::ComputerId;

use crate::bridge::controller::ffi;
use crate::computers::{ComputerFailure, PairingFailure};
use crate::controller::{ShellController, index, optional_index};
use crate::state::{
    Choice, ComputerPairing, ComputerRow, ComputersPage, Confirm, GamesStage, PairingStage,
    Refusal, Renewal, SearchRow, Shell,
};

#[derive(Clone, PartialEq)]
pub struct ComputersView {
    page: ffi::ComputersPage,
    paired: Vec<PairedView>,
    found: Vec<FoundView>,
    searched: bool,
    /// The row of the page that has the focus, or -1: what comes before the rows.
    focus: i32,
    /// The name of the computer that the page is about, or its address.
    name: String,
    games: i32,
    /// The open game that keeps it from being forgotten; -1 without one.
    blocker: i32,
    blocker_closes: bool,
    pairing: ffi::PairingStep,
    digits: String,
    renewal: ffi::DigitsRenewal,
    offers: ffi::GamesStep,
    offered: Vec<OfferedView>,
    start: StartView,
}

#[derive(Clone, PartialEq)]
struct PairedView {
    name: String,
    games: i32,
}

#[derive(Clone, PartialEq)]
struct FoundView {
    name: String,
    known: bool,
}

#[derive(Clone, PartialEq)]
struct OfferedView {
    title: String,
    cover: QUrl,
    added: bool,
    included: bool,
}

/// The dialog of a start that a computer holds or refused.
#[derive(Clone, PartialEq)]
struct StartView {
    computer: String,
    /// The title of the game open there; empty when it is not known.
    other: String,
    refusal: ffi::StartRefusal,
}

impl ComputersView {
    pub fn of(shell: &Shell, confirm: Option<Confirm>) -> Self {
        let mut view = Self {
            page: ffi::ComputersPage::NoComputersPage,
            paired: shell
                .paired_computers()
                .iter()
                .map(|computer| PairedView {
                    name: computer.name.clone(),
                    games: index(shell.games_of_computer(computer.id).count()),
                })
                .collect(),
            found: Vec::new(),
            searched: shell.searched_computers(),
            focus: -1,
            name: shell
                .shown_computer()
                .map(|computer| name_of(shell, computer))
                .unwrap_or_default(),
            games: 0,
            blocker: -1,
            blocker_closes: false,
            pairing: ffi::PairingStep::PairingConnects,
            digits: String::new(),
            renewal: ffi::DigitsRenewal::FirstDigits,
            offers: ffi::GamesStep::GamesReading,
            offered: Vec::new(),
            start: StartView::of(shell, confirm),
        };
        match shell.computers_page() {
            None => {}
            Some(ComputersPage::Search { .. }) => view.show_search(shell),
            Some(ComputersPage::Help) => view.page = ffi::ComputersPage::ComputerHelpPage,
            Some(ComputersPage::Computer { computer, focus }) => {
                view.page = ffi::ComputersPage::ComputerPage;
                view.focus = optional_index(ComputerRow::ALL.iter().position(|row| row == focus));
                view.games = index(shell.games_of_computer(*computer).count());
                if let Some((game, closes)) = shell.open_game_of(*computer) {
                    (view.blocker, view.blocker_closes) = (index(game), closes);
                }
            }
            Some(ComputersPage::Pairing(pairing)) => view.show_pairing(pairing),
            Some(ComputersPage::Games(games)) => view.show_games(&games.stage),
        }
        view
    }

    fn show_search(&mut self, shell: &Shell) {
        self.page = ffi::ComputersPage::ComputerSearchPage;
        let found = shell.found_computers();
        self.found = found
            .map(|(computer, known)| FoundView {
                name: computer.name.clone(),
                known,
            })
            .collect();
        self.focus = match shell.search_focus() {
            None => -1,
            Some(SearchRow::Found(address)) => optional_index(
                shell
                    .found_computers()
                    .position(|(computer, _)| computer.address == address),
            ),
            Some(SearchRow::Help) => index(self.found.len()),
            Some(SearchRow::Address) => index(self.found.len() + 1),
        };
    }

    fn show_pairing(&mut self, pairing: &ComputerPairing) {
        self.page = ffi::ComputersPage::ComputerPairingPage;
        self.name = pairing
            .name
            .clone()
            .unwrap_or_else(|| pairing.address.ip().to_string());
        self.pairing = match &pairing.stage {
            PairingStage::Connecting => ffi::PairingStep::PairingConnects,
            PairingStage::Digits(digits) => {
                self.digits.clone_from(digits);
                ffi::PairingStep::PairingShowsDigits
            }
            PairingStage::Failed(PairingFailure::Unreachable) => {
                ffi::PairingStep::PairingUnreachable
            }
            PairingStage::Failed(PairingFailure::WrongDigits | PairingFailure::Other) => {
                ffi::PairingStep::PairingRefused
            }
        };
        self.renewal = match pairing.renewal {
            None => ffi::DigitsRenewal::FirstDigits,
            Some(Renewal::WrongDigits) => ffi::DigitsRenewal::AfterWrongDigits,
            Some(Renewal::Expired) => ffi::DigitsRenewal::AfterExpiry,
        };
    }

    fn show_games(&mut self, stage: &GamesStage) {
        self.page = ffi::ComputersPage::ComputerGamesPage;
        self.offers = match stage {
            GamesStage::Reading => ffi::GamesStep::GamesReading,
            GamesStage::Nothing => ffi::GamesStep::NoGamesOffered,
            GamesStage::Failed(ComputerFailure::Unreachable) => ffi::GamesStep::GamesUnreachable,
            GamesStage::Failed(ComputerFailure::NotPaired) => ffi::GamesStep::GamesNotPaired,
            GamesStage::Failed(ComputerFailure::Other) => ffi::GamesStep::GamesUnreadable,
            GamesStage::Choose(choice) => {
                self.show_choice(choice);
                ffi::GamesStep::GamesChoice
            }
            GamesStage::Adding(_) => ffi::GamesStep::GamesAdding,
        };
    }

    fn show_choice(&mut self, choice: &Choice) {
        self.focus = optional_index(choice.focus);
        let games = choice.games.iter();
        self.offered = games
            .map(|offered| OfferedView {
                title: offered.game.title.clone(),
                cover: offered
                    .cover
                    .as_ref()
                    .and_then(|cover| cover.to_str())
                    .map(|cover| QUrl::from_local_file(&QString::from(cover)))
                    .unwrap_or_default(),
                added: offered.game.added,
                included: offered.included,
            })
            .collect();
    }

    /// As it follows `before`: a page and a dialog keep what they say while they
    /// fade out.
    pub fn after(self, before: &Self) -> Self {
        let start = if self.start.computer.is_empty() {
            before.start.clone()
        } else {
            self.start.clone()
        };
        if self.page == ffi::ComputersPage::NoComputersPage {
            Self {
                page: self.page,
                paired: self.paired,
                start,
                ..before.clone()
            }
        } else {
            Self { start, ..self }
        }
    }
}

impl StartView {
    fn of(shell: &Shell, confirm: Option<Confirm>) -> Self {
        let (game, refusal) = match confirm {
            Some(Confirm::WakingComputer | Confirm::CloseThere) => (shell.session_game(), None),
            Some(Confirm::StartRefused { game, refusal }) => (Some(game), Some(refusal)),
            _ => (None, None),
        };
        Self {
            computer: game
                .and_then(|game| shell.computer_of(game))
                .map(|computer| computer.name.clone())
                .unwrap_or_default(),
            other: shell.other_game_there().unwrap_or_default().to_owned(),
            refusal: match refusal {
                None | Some(Refusal::Unreachable) => ffi::StartRefusal::StartUnreachable,
                Some(Refusal::NotPaired) => ffi::StartRefusal::StartNotPaired,
                Some(Refusal::CannotShow) => ffi::StartRefusal::StartNotShown,
            },
        }
    }
}

fn name_of(shell: &Shell, computer: ComputerId) -> String {
    shell
        .paired_computer(computer)
        .map(|computer| computer.name.clone())
        .unwrap_or_default()
}

fn list<T>(
    items: &[T],
    fill: impl Fn(&T, &mut QMap<QMapPair_QString_QVariant>),
) -> QList<QVariant> {
    let items = items.iter().map(|item| {
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        fill(item, &mut map);
        QVariant::from(&map)
    });
    items.collect()
}

impl ShellController {
    pub(crate) fn computers_page(&self) -> ffi::ComputersPage {
        self.computers_view().page
    }

    pub(crate) fn paired_computers(&self) -> QList<QVariant> {
        list(&self.computers_view().paired, |computer, map| {
            let name = QString::from(computer.name.as_str());
            map.insert(QString::from("name"), QVariant::from(&name));
            map.insert(QString::from("games"), QVariant::from(&computer.games));
        })
    }

    pub(crate) fn found_computers(&self) -> QList<QVariant> {
        list(&self.computers_view().found, |computer, map| {
            let name = QString::from(computer.name.as_str());
            map.insert(QString::from("name"), QVariant::from(&name));
            map.insert(QString::from("known"), QVariant::from(&computer.known));
        })
    }

    pub(crate) fn computers_searched(&self) -> bool {
        self.computers_view().searched
    }

    pub(crate) fn computers_focus(&self) -> i32 {
        self.computers_view().focus
    }

    pub(crate) fn computer_name(&self) -> QString {
        QString::from(self.computers_view().name.as_str())
    }

    pub(crate) fn computer_games(&self) -> i32 {
        self.computers_view().games
    }

    pub(crate) fn computer_blocker(&self) -> i32 {
        self.computers_view().blocker
    }

    pub(crate) fn computer_blocker_closes(&self) -> bool {
        self.computers_view().blocker_closes
    }

    pub(crate) fn pairing_step(&self) -> ffi::PairingStep {
        self.computers_view().pairing
    }

    pub(crate) fn pairing_digits(&self) -> QString {
        QString::from(self.computers_view().digits.as_str())
    }

    pub(crate) fn digits_renewal(&self) -> ffi::DigitsRenewal {
        self.computers_view().renewal
    }

    pub(crate) fn games_step(&self) -> ffi::GamesStep {
        self.computers_view().offers
    }

    pub(crate) fn offered_games(&self) -> QList<QVariant> {
        list(&self.computers_view().offered, |game, map| {
            let title = QString::from(game.title.as_str());
            map.insert(QString::from("title"), QVariant::from(&title));
            map.insert(QString::from("cover"), QVariant::from(&game.cover));
            map.insert(QString::from("added"), QVariant::from(&game.added));
            map.insert(QString::from("included"), QVariant::from(&game.included));
        })
    }

    pub(crate) fn start_computer(&self) -> QString {
        QString::from(self.computers_view().start.computer.as_str())
    }

    pub(crate) fn other_game_there(&self) -> QString {
        QString::from(self.computers_view().start.other.as_str())
    }

    pub(crate) fn start_refusal(&self) -> ffi::StartRefusal {
        self.computers_view().start.refusal
    }
}
