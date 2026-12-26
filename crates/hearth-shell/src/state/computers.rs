//! The computers whose games are played here: adding one, its page, and the
//! choice of its games (`docs/design/content.md`, "Games of a computer").

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::PathBuf;

use hearth_design::text_entry::{Charset, Kind, Limit, Request as TextRequest};
use hearth_library::{ComputerId, PairedComputer};

use super::add::vertical;
use super::{
    Accepts, Act, Confirm, Dialog, Direction, Effect, MenuOver, NoticeKind, Screen, Shell, Subject,
    TextSubject,
};
use crate::computers::{
    ComputerFailure, Event, FoundComputer, OfferedGame, PairingFailure, Request, typed_address,
};

/// What the console knows of the computers, and the pages about them that are
/// open.
#[derive(Debug, Clone, Default)]
pub(super) struct Computers {
    paired: Vec<PairedComputer>,
    /// Those that answered since the page that lists them opened. None moves.
    found: Vec<FoundComputer>,
    /// Whether the network was searched once since.
    searched: bool,
    /// Those that said that they no longer know the console.
    strangers: BTreeSet<ComputerId>,
    /// The one that the player asked to forget, until it has gone.
    forgetting: Option<ComputerId>,
    /// The last one shows.
    pages: Vec<Page>,
    under_way: UnderWay,
}

/// What was asked and goes on until it is told to stop.
#[derive(Debug, Clone, Copy, Default)]
struct UnderWay {
    search: bool,
    pairing: bool,
    games: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Page {
    /// The computers of the network.
    Search {
        /// None until the player moves: the first row then has the focus.
        focus: Option<SearchRow>,
    },
    /// How to prepare a computer.
    Help,
    Computer {
        computer: ComputerId,
        focus: ComputerRow,
    },
    Pairing(Pairing),
    Games(OfferedGames),
}

/// A row of the page that lists the computers of the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchRow {
    Found(SocketAddr),
    Help,
    Address,
}

/// A row of the page of a computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComputerRow {
    ChooseGames,
    Forget,
}

impl ComputerRow {
    pub const ALL: [Self; 2] = [Self::ChooseGames, Self::Forget];
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pairing {
    pub address: SocketAddr,
    /// None for an address that the player typed.
    pub name: Option<String>,
    /// The computer that the player pairs again.
    again: Option<ComputerId>,
    pub stage: PairingStage,
    /// Why the digits that show are not the first ones.
    pub renewal: Option<Renewal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PairingStage {
    Connecting,
    Digits(String),
    Failed(PairingFailure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Renewal {
    /// Others were typed.
    WrongDigits,
    /// None were typed in time.
    Expired,
}

/// The choice of the games of a computer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OfferedGames {
    pub computer: ComputerId,
    pub stage: GamesStage,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GamesStage {
    Reading,
    /// It offers none.
    Nothing,
    Failed(ComputerFailure),
    Choose(Choice),
    Adding(Choice),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Choice {
    /// Those already on the console last.
    pub games: Vec<Offered>,
    /// None for the button that adds those included.
    pub focus: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Offered {
    pub game: OfferedGame,
    pub cover: Option<PathBuf>,
    pub included: bool,
}

impl Choice {
    fn new(mut games: Vec<OfferedGame>) -> Self {
        games.sort_by_key(|game| game.added);
        let games = games.into_iter().map(|game| Offered {
            game,
            cover: None,
            included: false,
        });
        Self {
            games: games.collect(),
            focus: None,
        }
    }

    /// The numbers of the games included.
    pub fn included(&self) -> Vec<u32> {
        let included = self.games.iter().filter(|offered| offered.included);
        included.map(|offered| offered.game.number).collect()
    }

    fn move_focus(&mut self, direction: Direction) -> bool {
        let last = self.games.len() - 1;
        self.focus = match (direction, self.focus) {
            (Direction::Up, Some(0)) => None,
            (Direction::Up, Some(focus)) => Some(focus - 1),
            (Direction::Down, None) => Some(0),
            (Direction::Down, Some(focus)) if focus < last => Some(focus + 1),
            _ => return false,
        };
        true
    }
}

/// What A does on the page that shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ComputersAccept {
    Search(SearchRow),
    Page(ComputerRow),
    Pair,
    Read,
    Add,
    Offered(usize),
}

impl Page {
    /// The paired computer that it is about.
    fn computer(&self) -> Option<ComputerId> {
        match self {
            Self::Computer { computer, .. } => Some(*computer),
            Self::Games(games) => Some(games.computer),
            Self::Search { .. } | Self::Help | Self::Pairing(_) => None,
        }
    }
}

impl Computers {
    fn is_paired(&self, id: ComputerId) -> bool {
        self.paired.iter().any(|computer| computer.id == id)
    }

    pub(super) fn pages(&self) -> &[Page] {
        &self.pages
    }

    fn search_rows(&self) -> Vec<SearchRow> {
        let found = self.found.iter();
        let found = found.map(|computer| SearchRow::Found(computer.address));
        found.chain([SearchRow::Help, SearchRow::Address]).collect()
    }

    /// The choice that shows, of the games of `computer`.
    fn choice_mut(&mut self, computer: ComputerId) -> Option<&mut Choice> {
        match self.pages.last_mut() {
            Some(Page::Games(OfferedGames {
                computer: shown,
                stage: GamesStage::Choose(choice) | GamesStage::Adding(choice),
            })) if *shown == computer => Some(choice),
            _ => None,
        }
    }

    pub(super) fn is_a_stranger(&mut self, id: ComputerId) {
        self.strangers.insert(id);
    }

    #[cfg(test)]
    pub(super) fn hash_place(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (&self.pages, &self.found, self.searched).hash(hasher);
        self.strangers.hash(hasher);
        for computer in &self.paired {
            (computer.id, &computer.name).hash(hasher);
        }
    }
}

impl Shell {
    /// Whether a page about the computers shows, under quick access or not.
    pub fn computers_open(&self) -> bool {
        matches!(
            self.screen,
            Screen::Computers { .. }
                | Screen::QuickAccess {
                    over: MenuOver::Computers { .. },
                    ..
                }
        )
    }

    pub fn computers_page(&self) -> Option<&Page> {
        self.computers.pages.last()
    }

    pub fn paired_computers(&self) -> &[PairedComputer] {
        &self.computers.paired
    }

    pub fn paired_computer(&self, id: ComputerId) -> Option<&PairedComputer> {
        self.computers
            .paired
            .iter()
            .find(|computer| computer.id == id)
    }

    /// The computers found, and whether each needs no pairing.
    pub fn found_computers(&self) -> impl Iterator<Item = (&FoundComputer, bool)> {
        let found = self.computers.found.iter();
        found.map(|computer| (computer, self.known(computer).is_some()))
    }

    /// Whether the network was searched once since the page opened.
    pub fn searched_computers(&self) -> bool {
        self.computers.searched
    }

    /// The computer found, when it still knows the console.
    fn known(&self, found: &FoundComputer) -> Option<ComputerId> {
        found
            .paired
            .filter(|&id| self.computers.is_paired(id))
            .filter(|id| !self.computers.strangers.contains(id))
    }

    /// The focused row of the search, while it shows.
    pub fn search_focus(&self) -> Option<SearchRow> {
        match self.computers_page()? {
            Page::Search { focus } => {
                focus.or_else(|| self.computers.search_rows().first().copied())
            }
            _ => None,
        }
    }

    /// The games of a computer that are on the console.
    pub fn games_of_computer(&self, id: ComputerId) -> impl Iterator<Item = usize> {
        let rows = self.library.rows().iter().copied();
        rows.filter(move |&game| {
            let game = self.library.get(game);
            game.is_some_and(|game| game.computer == Some(id))
        })
    }

    /// The game of the computer that keeps it from being forgotten, and whether it
    /// is closing.
    pub fn open_game_of(&self, id: ComputerId) -> Option<(usize, bool)> {
        let (game, closing) = self.blocked_by()?;
        let of_computer = self.library.get(game)?.computer == Some(id);
        of_computer.then_some((game, closing))
    }

    pub(super) fn open_computer(&mut self, computer: ComputerId) {
        self.open_computers(Page::Computer {
            computer,
            focus: ComputerRow::ChooseGames,
        });
    }

    pub(super) fn open_search(&mut self) {
        self.computers.found.clear();
        self.computers.searched = false;
        self.open_computers(Page::Search { focus: None });
    }

    fn open_computers(&mut self, page: Page) {
        self.computers.pages.push(page);
        self.screen = Screen::Computers { dialog: None };
    }

    /// Pairs again with a computer that no longer knows the console.
    pub(super) fn pair_again(&mut self, id: ComputerId) -> Vec<Effect> {
        let Some(computer) = self.paired_computer(id) else {
            return Vec::new();
        };
        let (address, name) = (computer.address, Some(computer.name.clone()));
        self.open_pairing(address, name, Some(id))
    }

    fn open_pairing(
        &mut self,
        address: SocketAddr,
        name: Option<String>,
        again: Option<ComputerId>,
    ) -> Vec<Effect> {
        self.open_computers(Page::Pairing(Pairing {
            address,
            name,
            again,
            stage: PairingStage::Connecting,
            renewal: None,
        }));
        self.pair()
    }

    /// Asks the computer of the page for digits, for the first time or again.
    fn pair(&mut self) -> Vec<Effect> {
        let Some(Page::Pairing(pairing)) = self.computers.pages.last_mut() else {
            return Vec::new();
        };
        pairing.stage = PairingStage::Connecting;
        self.computers.under_way.pairing = true;
        vec![Effect::Computers(Request::Pair {
            address: pairing.address,
            again: pairing.again,
        })]
    }

    fn read_games(&mut self, computer: ComputerId) -> Vec<Effect> {
        self.computers.pages.push(Page::Games(OfferedGames {
            computer,
            stage: GamesStage::Reading,
        }));
        self.computers.under_way.games = true;
        vec![Effect::Computers(Request::Games { computer })]
    }

    /// The page that shows gives way to the one under it, or to the screen that
    /// opened the first.
    fn leave_computers_page(&mut self) {
        self.computers.pages.pop();
        if self.computers.pages.is_empty() {
            self.leave_computers();
        }
    }

    /// The pages give way to the screen that opened them, the page "Add" or
    /// home, under quick access if it is open.
    fn leave_computers(&mut self) {
        if !self.computers_open() {
            return;
        }
        let (screen, under_menu) = if self.add.is_some() {
            (Screen::Add { dialog: None }, MenuOver::Add { dialog: None })
        } else {
            (Screen::HOME, MenuOver::HOME)
        };
        match &mut self.screen {
            Screen::QuickAccess { over, .. } => *over = under_menu,
            current => *current = screen,
        }
    }

    pub(super) fn computers_accepts(&self) -> Accepts {
        let accept = match self.computers_page() {
            Some(Page::Search { .. }) => self.search_focus().map(ComputersAccept::Search),
            Some(Page::Computer { focus, .. }) => Some(ComputersAccept::Page(*focus)),
            Some(Page::Pairing(pairing)) => match pairing.stage {
                PairingStage::Failed(_) => Some(ComputersAccept::Pair),
                PairingStage::Connecting | PairingStage::Digits(_) => None,
            },
            Some(Page::Games(games)) => match &games.stage {
                GamesStage::Reading | GamesStage::Adding(_) => None,
                GamesStage::Failed(ComputerFailure::NotPaired) => Some(ComputersAccept::Pair),
                GamesStage::Nothing | GamesStage::Failed(_) => Some(ComputersAccept::Read),
                GamesStage::Choose(choice) => Some(
                    choice
                        .focus
                        .map_or(ComputersAccept::Add, ComputersAccept::Offered),
                ),
            },
            Some(Page::Help) | None => None,
        };
        accept.map_or(Accepts::Nothing, Accepts::Computers)
    }

    pub(super) fn act_computers(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        match action {
            Act::Back => {
                self.leave_computers_page();
                Vec::new()
            }
            Act::Accept => match self.computers_accepts() {
                Accepts::Computers(accept) => self.accept_computers(accept),
                _ => Vec::new(),
            },
            Act::Move(direction) => {
                if self.move_on_computers(direction) {
                    Vec::new()
                } else {
                    self.boundary(Some(direction), repeat)
                }
            }
        }
    }

    fn move_on_computers(&mut self, direction: Direction) -> bool {
        let focused = self.search_focus();
        let rows = self.computers.search_rows();
        match self.computers.pages.last_mut() {
            Some(Page::Search { focus }) => {
                let next = focused.and_then(|row| vertical(&rows, row, direction));
                *focus = next.or(*focus);
                next.is_some()
            }
            Some(Page::Computer { focus, .. }) => {
                let next = vertical(&ComputerRow::ALL, *focus, direction);
                *focus = next.unwrap_or(*focus);
                next.is_some()
            }
            Some(Page::Games(OfferedGames {
                stage: GamesStage::Choose(choice),
                ..
            })) => choice.move_focus(direction),
            _ => false,
        }
    }

    fn accept_computers(&mut self, accept: ComputersAccept) -> Vec<Effect> {
        match accept {
            ComputersAccept::Search(SearchRow::Found(address)) => self.choose_found(address),
            ComputersAccept::Search(SearchRow::Help) => {
                self.computers.pages.push(Page::Help);
                Vec::new()
            }
            ComputersAccept::Search(SearchRow::Address) => {
                self.ask_address(TextSubject::ComputerAddress, String::new());
                Vec::new()
            }
            ComputersAccept::Page(ComputerRow::ChooseGames) => match self.shown_computer() {
                Some(computer) => self.read_games(computer),
                None => Vec::new(),
            },
            ComputersAccept::Page(ComputerRow::Forget) => {
                self.ask_to_forget();
                Vec::new()
            }
            ComputersAccept::Pair => match self.shown_computer() {
                Some(computer) => {
                    self.computers.pages.pop();
                    self.pair_again(computer)
                }
                None => self.pair(),
            },
            ComputersAccept::Read => {
                let computer = self.shown_computer();
                self.computers.pages.pop();
                computer.map_or_else(Vec::new, |computer| self.read_games(computer))
            }
            ComputersAccept::Add => self.add_offered(),
            ComputersAccept::Offered(index) => {
                self.toggle_offered(index);
                Vec::new()
            }
        }
    }

    /// The paired computer that the page that shows is about.
    pub fn shown_computer(&self) -> Option<ComputerId> {
        self.computers_page()?.computer()
    }

    fn choose_found(&mut self, address: SocketAddr) -> Vec<Effect> {
        let found = self.computers.found.iter();
        let Some(found) = found.clone().find(|found| found.address == address) else {
            return Vec::new();
        };
        match self.known(found) {
            Some(computer) => {
                self.open_computer(computer);
                Vec::new()
            }
            None => {
                let (name, again) = (found.name.clone(), found.paired);
                self.open_pairing(address, Some(name), again)
            }
        }
    }

    fn ask_address(&mut self, subject: TextSubject, typed: String) {
        let request = TextRequest {
            text: typed,
            kind: Kind::Address,
            min_chars: 1,
            max: Limit::Chars(64),
            charset: Charset::VisibleAscii,
        };
        self.ask_text(subject, request, |shell, text| {
            let Some(text) = text else {
                return Vec::new();
            };
            match typed_address(&text) {
                Some(address) => shell.open_pairing(address, None, None),
                None => {
                    shell.ask_address(TextSubject::WrongAddress, text);
                    Vec::new()
                }
            }
        });
    }

    fn ask_to_forget(&mut self) {
        let Some(computer) = self.shown_computer() else {
            return;
        };
        match self.open_game_of(computer) {
            Some((game, closing)) => {
                let kind = if closing {
                    NoticeKind::GameClosing
                } else {
                    NoticeKind::CloseFirst
                };
                self.notify(kind, Subject::Game(game));
            }
            None => {
                self.screen = Screen::Computers {
                    dialog: Some(Dialog::new(Confirm::ForgetComputer)),
                };
            }
        }
    }

    /// The player confirmed that the computer whose page shows goes, with its
    /// games.
    pub(super) fn forget_computer(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let Some(computer) = self.shown_computer() else {
            return Vec::new();
        };
        self.leave_computers_page();
        let games: Vec<_> = self.games_of_computer(computer).collect();
        for game in games {
            if let Some(id) = self.unlist(game) {
                self.import_removes(id);
            }
        }
        self.computers.forgetting = Some(computer);
        vec![Effect::Computers(Request::Forget { computer })]
    }

    fn add_offered(&mut self) -> Vec<Effect> {
        let Some(Page::Games(OfferedGames { computer, stage })) = self.computers.pages.last_mut()
        else {
            return Vec::new();
        };
        let (computer, GamesStage::Choose(choice)) = (*computer, &*stage) else {
            return Vec::new();
        };
        let games = choice.included();
        if games.is_empty() {
            self.notify(NoticeKind::NothingToAdd, Subject::Computers);
            return Vec::new();
        }
        *stage = GamesStage::Adding(choice.clone());
        vec![Effect::Computers(Request::Add { computer, games })]
    }

    fn toggle_offered(&mut self, index: usize) {
        let choice = self
            .shown_computer()
            .and_then(|computer| self.computers.choice_mut(computer));
        let Some(offered) = choice.and_then(|choice| choice.games.get_mut(index)) else {
            return;
        };
        if offered.game.added {
            self.notify(NoticeKind::AlreadyOnConsole, Subject::Computers);
        } else {
            offered.included = !offered.included;
        }
    }

    pub(super) fn computers_reported(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Computers(paired) => self.pairings_changed(paired),
            Event::Found(found) => self.computers_found(found),
            Event::Digits(digits) => {
                if let Some(Page::Pairing(pairing)) = self.computers.pages.last_mut() {
                    if matches!(pairing.stage, PairingStage::Digits(_)) {
                        pairing.renewal = Some(Renewal::Expired);
                    }
                    pairing.stage = PairingStage::Digits(digits);
                }
            }
            Event::Paired(computer) => {
                self.computers.under_way.pairing = false;
                self.computers.strangers.remove(&computer);
                if let Some(Page::Pairing(_)) = self.computers.pages.last() {
                    self.computers.pages.pop();
                    return self.read_games(computer);
                }
            }
            Event::PairingFailed(failure) => return self.pairing_failed(failure),
            Event::Offered { computer, games } => self.offered(computer, games),
            Event::Cover {
                computer,
                number,
                file,
            } => {
                let games = self.computers.choice_mut(computer);
                let games = games.map_or(&mut [][..], |choice| &mut choice.games);
                if let Some(offered) = games.iter_mut().find(|it| it.game.number == number) {
                    offered.cover = Some(file);
                }
            }
            Event::Added { computer, games } => self.added_games(computer, games),
        }
        Vec::new()
    }

    /// The pages about a computer that is gone close, and the focus of the page
    /// "Add" leaves its row.
    fn pairings_changed(&mut self, paired: Vec<PairedComputer>) {
        let rows = self.add_rows();
        self.computers.paired = paired;
        self.follow_add_rows(&rows);
        if let Some(id) = self.computers.forgetting.take()
            && self.computers.is_paired(id)
        {
            self.notify(NoticeKind::ComputerNotForgotten, Subject::Computers);
        }
        let mut pages = std::mem::take(&mut self.computers.pages);
        let open = !pages.is_empty();
        let shown = pages.len();
        pages.retain(|page| {
            page.computer()
                .is_none_or(|id| self.computers.is_paired(id))
        });
        if pages.len() < shown {
            self.dismiss_computers_dialog();
        }
        self.computers.pages = pages;
        if open && self.computers.pages.is_empty() {
            self.leave_computers();
        }
    }

    fn computers_found(&mut self, found: Vec<FoundComputer>) {
        self.computers.searched = true;
        for computer in found {
            let mut listed = self.computers.found.iter_mut();
            match listed.find(|listed| listed.address == computer.address) {
                Some(listed) => *listed = computer,
                None => self.computers.found.push(computer),
            }
        }
    }

    /// New digits take the place of those typed wrong.
    fn pairing_failed(&mut self, failure: PairingFailure) -> Vec<Effect> {
        self.computers.under_way.pairing = false;
        let Some(Page::Pairing(pairing)) = self.computers.pages.last_mut() else {
            return Vec::new();
        };
        if failure == PairingFailure::WrongDigits {
            pairing.renewal = Some(Renewal::WrongDigits);
            return self.pair();
        }
        pairing.renewal = None;
        pairing.stage = PairingStage::Failed(failure);
        Vec::new()
    }

    fn offered(&mut self, computer: ComputerId, games: Result<Vec<OfferedGame>, ComputerFailure>) {
        if games == Err(ComputerFailure::NotPaired) {
            self.computers.is_a_stranger(computer);
        }
        if let Some(Page::Games(page)) = self.computers.pages.last_mut()
            && page.computer == computer
            && page.stage == GamesStage::Reading
        {
            page.stage = match games {
                Err(failure) => GamesStage::Failed(failure),
                Ok(games) if games.is_empty() => GamesStage::Nothing,
                Ok(games) => GamesStage::Choose(Choice::new(games)),
            };
        }
    }

    /// Home shows with the focus on the first of the games added, if the player
    /// waits for them.
    fn added_games(&mut self, computer: ComputerId, games: usize) {
        let kind = if games == 0 {
            NoticeKind::GamesNotAdded
        } else {
            NoticeKind::GamesAdded(games)
        };
        self.notify(kind, Subject::Computers);
        let Some(Page::Games(page)) = self.computers.pages.last_mut() else {
            return;
        };
        if page.computer != computer {
            return;
        }
        let GamesStage::Adding(choice) = &page.stage else {
            return;
        };
        if games == 0 {
            page.stage = GamesStage::Choose(choice.clone());
            return;
        }
        self.add = None;
        self.leave_computers();
        self.computers.pages.clear();
        let first = self.recent().games().iter().position(|&game| {
            let game = self.library.get(game);
            game.is_some_and(|game| game.computer == Some(computer))
        });
        self.home.show_recent(first.unwrap_or(0));
    }

    /// Closes the dialog of the pages, under quick access or not.
    fn dismiss_computers_dialog(&mut self) {
        if let Screen::Computers { dialog }
        | Screen::QuickAccess {
            over: MenuOver::Computers { dialog },
            ..
        } = &mut self.screen
        {
            *dialog = None;
        }
    }

    /// Nobody types digits while the console sleeps: the pairing under way is
    /// given up.
    pub(super) fn computers_sleep(&mut self) {
        self.screen = Screen::Computers { dialog: None };
        if self.computers.under_way.pairing {
            self.leave_computers_page();
        }
    }

    /// Whether the player is at a computer, typing the first digits.
    pub(super) fn waits_for_digits(&self) -> bool {
        matches!(
            self.computers_page(),
            Some(Page::Pairing(Pairing {
                stage: PairingStage::Digits(_),
                renewal: None | Some(Renewal::WrongDigits),
                ..
            }))
        )
    }

    /// Stops what the pages asked for once they have closed, and the search
    /// while the console sleeps.
    pub(super) fn follow_computers(&mut self, asleep: bool) -> Vec<Effect> {
        if !self.computers_open() {
            self.computers.pages.clear();
        }
        let pages = &self.computers.pages;
        let searches = !asleep && pages.iter().any(|page| matches!(page, Page::Search { .. }));
        let pairs = matches!(pages.last(), Some(Page::Pairing(_)));
        let offers = matches!(pages.last(), Some(Page::Games(_)));
        let under_way = &mut self.computers.under_way;
        let mut requests = Vec::new();
        if searches != std::mem::replace(&mut under_way.search, searches) {
            requests.push(if searches {
                Request::Find
            } else {
                Request::StopFinding
            });
        }
        if !pairs && std::mem::take(&mut under_way.pairing) {
            requests.push(Request::StopPairing);
        }
        if !offers && std::mem::take(&mut under_way.games) {
            requests.push(Request::LeaveGames);
        }
        requests.into_iter().map(Effect::Computers).collect()
    }
}
