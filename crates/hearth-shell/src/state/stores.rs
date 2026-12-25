//! The page of a store, over the page "Add": the games of the account, and what is done with
//! the store itself (`docs/design/content.md`, "Stores").

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use hearth_design::sounds::Sound;
use hearth_games::GameId;
use hearth_library::{Game, Hold, InStore, Need, StoreError, TransferId};

use super::add::{AddRow, vertical};
use super::app_updates::UpdateSource;
use super::home::step_in_grid;
use super::sign_in::SignInStep;
use super::{
    Accepts, Act, Confirm, Dialog, Direction, Effect, LibraryTab, NoticeKind, Screen, Shell,
    Subject,
};
use crate::stores::{Account, Code, Command, Known, NotBrought, Offer, Report};

/// A tab of the page. The second one shows while the console has a game of the account, the third
/// while the store has a newer version of one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StoreTab {
    #[default]
    All,
    OnConsole,
    Updates,
}

/// What the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreContent {
    /// Nobody is signed in.
    SignedOut,
    SigningIn(SignInStep),
    /// The games were never listed, and are on their way.
    Waiting,
    /// They were never listed, and cannot be.
    NoGames(NotListed),
    Games,
}

/// Why the games of the account are not listed, or not those that it has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotListed {
    NotConnected,
    Unanswered,
    /// The store ended the session: the player has to sign in again.
    SessionEnded,
    Failed,
}

/// What the console has of a game of the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfferStanding {
    NotHere,
    /// Its transfer is asked for.
    Asked,
    /// This one brings it.
    Coming(TransferId),
    /// It is at this place in the library.
    Here(usize),
    /// It is at this place, older than what the store has.
    Older(usize),
}

/// An entry of the options of a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreOption {
    SignOut,
    Remove,
}

/// What A does on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreAccept {
    Game(GameId, OfferStanding),
    TryAgain,
    SignIn,
    Option(StoreOption),
}

/// Why something was not done at a store.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StoreNotice {
    NoRoom,
    /// The game of this title is not in the list of transfers.
    NotBrought(String),
    /// The game of this title needs the program of another store.
    NeedsOtherStore(String),
    /// The store of this name.
    NoAnswer(String),
    NotSignedIn(String),
    NotSignedOut(String),
    NotRemoved(String),
}

#[derive(Debug, Clone, Default)]
pub(super) struct Stores {
    /// By the ids of their programs.
    known: BTreeMap<GameId, Kept>,
    page: Option<Page>,
    options: Option<Options>,
    /// The games whose transfers are asked for.
    asked: Vec<GameId>,
    /// The programs of those being removed.
    leaving: Vec<Game>,
}

/// What is known of a store.
#[derive(Debug, Clone)]
struct Kept {
    known: Known,
    listing: Listing,
    /// Whether it checks what its page gave.
    signing_in: bool,
}

/// Whether the store lists what the account has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    NotAsked,
    Asked,
    Answered,
    Failed(NotListed),
}

#[derive(Debug, Clone, Copy)]
struct Page {
    store: GameId,
    tab: StoreTab,
    /// None for the first game.
    focus: Option<GameId>,
    /// Where it was: a game that is no longer listed gives the focus to the one that took its
    /// place.
    place: usize,
}

/// The options of a store, over its row or its page.
#[derive(Debug, Clone, Copy)]
struct Options {
    store: GameId,
    focus: StoreOption,
}

/// What shows, for the sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Scene {
    store: Option<GameId>,
    tab: StoreTab,
    focus: Option<usize>,
    option: Option<StoreOption>,
}

impl NotListed {
    fn of(error: StoreError) -> Self {
        match error {
            StoreError::Network => Self::Unanswered,
            StoreError::SignedOut => Self::SessionEnded,
            _ => Self::Failed,
        }
    }
}

impl StoreTab {
    const ALL: [Self; 3] = [Self::All, Self::OnConsole, Self::Updates];
}

impl Shell {
    /// Whether the page of a store is open, under the list of the transfers or not.
    pub fn store_open(&self) -> bool {
        self.stores.page.is_some()
    }

    /// Whether it shows, with the options of the store over it or not.
    pub fn store_is_shown(&self) -> bool {
        self.store_open() && !self.transfers_open()
    }

    /// Whether the games on it take the presses.
    pub(super) fn store_grid_in_front(&self) -> bool {
        self.add_is_in_front()
            && self.store_is_shown()
            && self.store_option().is_none()
            && self.store_content() == Some(StoreContent::Games)
    }

    fn store_kept(&self) -> Option<&Kept> {
        self.stores.known.get(&self.stores.page?.store)
    }

    fn store_account(&self) -> Option<&Account> {
        self.store_kept()?.known.account.as_ref()
    }

    /// The program of the store whose page is open.
    pub fn store(&self) -> Option<&Game> {
        self.library.store(&self.stores.page?.store)
    }

    /// The id of the recipe of that store.
    pub fn store_recipe(&self) -> Option<&str> {
        Some(&self.store_kept()?.known.store)
    }

    /// The name of the player at the store `id`; empty for an account without one, and none
    /// while nobody is signed in.
    pub fn store_player(&self, id: &GameId) -> Option<&str> {
        let account = self.stores.known.get(id)?.known.account.as_ref()?;
        Some(&account.name)
    }

    pub fn store_content(&self) -> Option<StoreContent> {
        if let Some(step) = self.sign_in_step(&self.stores.page?.store) {
            return Some(StoreContent::SigningIn(step));
        }
        let Some(kept) = self.store_kept() else {
            return Some(StoreContent::Waiting);
        };
        Some(match (&kept.known.account, self.store_not_listed()) {
            (Some(_), Some(ended @ NotListed::SessionEnded)) => StoreContent::NoGames(ended),
            (Some(account), _) if account.games.is_some() => StoreContent::Games,
            (None, None) => StoreContent::SignedOut,
            (Some(_), None) => StoreContent::Waiting,
            (_, Some(why)) => StoreContent::NoGames(why),
        })
    }

    /// Why the store does not list what the account has now.
    pub fn store_not_listed(&self) -> Option<NotListed> {
        match self.store_kept()?.listing {
            _ if !self.connected() => Some(NotListed::NotConnected),
            Listing::Failed(why) => Some(why),
            Listing::NotAsked | Listing::Asked | Listing::Answered => None,
        }
    }

    pub fn store_tab(&self) -> StoreTab {
        let tab = self.stores.page.map(|page| page.tab);
        tab.filter(|tab| self.store_tabs().contains(tab))
            .unwrap_or_default()
    }

    pub fn store_tabs(&self) -> &'static [StoreTab] {
        let here = self.games_of_stores();
        let mut offers = self.offers().iter();
        let shown = if !offers.any(|offer| here.contains_key(&offer.id)) {
            1
        } else if self.newer_of_page().is_empty() {
            2
        } else {
            3
        };
        &StoreTab::ALL[..shown]
    }

    /// The stores that a game of the console came from and where someone is signed in.
    pub(super) fn stores_in_use(&self) -> Vec<GameId> {
        let here = self.library.rows().iter();
        let used: BTreeSet<_> = here
            .filter_map(|&at| self.library.get(at)?.store.as_ref())
            .map(|copy| GameId::of_recipe(&copy.game.store))
            .collect();
        let known = self.stores.known.iter();
        known
            .filter(|(id, kept)| kept.known.account.is_some() && used.contains(id))
            .map(|(id, _)| *id)
            .collect()
    }

    /// The games of the console that the store `id` has another version of, with what it has.
    pub fn newer_in_store(&self, id: &GameId) -> Vec<&Offer> {
        let account = self.stores.known.get(id);
        let account = account.and_then(|kept| kept.known.account.as_ref());
        let Some(offers) = account.and_then(|account| account.games.as_ref()) else {
            return Vec::new();
        };
        let here = self.games_of_stores();
        let is_newer = |offer: &&Offer| {
            let at = here.get(&offer.id);
            let game = at.and_then(|&at| self.library.get(at));
            let copy = game.filter(|game| game.files.is_some());
            let copy = copy.and_then(|game| game.store.as_ref());
            let version = offer.game.version.as_ref();
            (version.zip(copy)).is_some_and(|(version, copy)| *version != copy.version)
        };
        offers.iter().filter(is_newer).collect()
    }

    fn newer_of_page(&self) -> Vec<&Offer> {
        let page = self.stores.page;
        page.map_or_else(Vec::new, |page| self.newer_in_store(&page.store))
    }

    /// The games of the console that came from stores, by their places in the library.
    fn games_of_stores(&self) -> HashMap<GameId, usize> {
        let rows = self.library.rows().iter();
        rows.filter_map(|&at| {
            let game = self.library.get(at)?;
            game.store.is_some().then_some((game.id, at))
        })
        .collect()
    }

    fn offers(&self) -> &[Offer] {
        let games = self
            .store_account()
            .and_then(|account| account.games.as_ref());
        games.map_or(&[], |games| games)
    }

    /// The games of the account, by their titles, on the tab or not.
    pub fn store_offers(&self) -> Option<Arc<[Offer]>> {
        self.store_account()?.games.clone()
    }

    /// The games of the tab, by their titles.
    pub fn store_games(&self) -> Vec<&Offer> {
        let offers = self.offers().iter();
        match self.store_tab() {
            StoreTab::All => offers.collect(),
            StoreTab::OnConsole => {
                let here = self.games_of_stores();
                offers
                    .filter(|offer| here.contains_key(&offer.id))
                    .collect()
            }
            StoreTab::Updates => self.newer_of_page(),
        }
    }

    /// The places, in the tab, of the games that the console has something of, and what.
    pub fn store_standings(&self) -> Vec<(usize, OfferStanding)> {
        let here = self.games_of_stores();
        let asked = self.stores.asked.iter();
        let asked = asked.map(|id| (*id, OfferStanding::Asked));
        let entries = self.transfers.entries().iter();
        let coming = entries.filter_map(|entry| {
            let coming = OfferStanding::Coming(entry.transfer.id);
            Some((entry.program?, coming))
        });
        let under_way = asked.chain(coming);
        let known: HashMap<_, _> = if self.store_tab() == StoreTab::Updates {
            let older = here.iter().map(|(id, &at)| (*id, OfferStanding::Older(at)));
            older.chain(under_way).collect()
        } else {
            let here = here.iter().map(|(id, &at)| (*id, OfferStanding::Here(at)));
            under_way.chain(here).collect()
        };
        let games = self.store_games().into_iter().enumerate();
        games
            .filter_map(|(place, offer)| Some((place, *known.get(&offer.id)?)))
            .collect()
    }

    /// The place of the focused game in the tab.
    pub fn store_focus(&self) -> Option<usize> {
        let page = self.stores.page?;
        let games = self.store_games();
        let last = games.len().checked_sub(1)?;
        let Some(focus) = page.focus else {
            return Some(0);
        };
        let place = games.iter().position(|offer| offer.id == focus);
        Some(place.unwrap_or(page.place.min(last)))
    }

    /// The focused game, and what the console has of it.
    pub fn store_game(&self) -> Option<(&Offer, OfferStanding)> {
        let offer = self.store_games().get(self.store_focus()?).copied()?;
        Some((offer, self.offer_standing(&offer.id)))
    }

    /// What the console has of a game of the account.
    pub fn offer_standing(&self, id: &GameId) -> OfferStanding {
        let here = self.library.position(id);
        let updates = self.store_tab() == StoreTab::Updates;
        if let Some(game) = here.filter(|_| !updates) {
            return OfferStanding::Here(game);
        }
        let mut transfers = self.transfers.entries().iter();
        match transfers.find(|entry| entry.program == Some(*id)) {
            Some(entry) => OfferStanding::Coming(entry.transfer.id),
            None if self.stores.asked.contains(id) => OfferStanding::Asked,
            None => here.map_or(OfferStanding::NotHere, OfferStanding::Older),
        }
    }

    /// The program of the store whose options are open.
    pub fn store_of_options(&self) -> Option<&Game> {
        self.library.store(&self.stores.options?.store)
    }

    /// The focused entry of the options, while they are open.
    pub fn store_option(&self) -> Option<StoreOption> {
        let options = self.stores.options?;
        let entries = self.options_of_store(&options.store);
        Some(options.focus)
            .filter(|focus| entries.contains(focus))
            .or(entries.first().copied())
    }

    /// The entries of the options; none while they are closed.
    pub fn store_options(&self) -> &'static [StoreOption] {
        let options = self.stores.options;
        options.map_or(&[], |options| self.options_of_store(&options.store))
    }

    fn options_of_store(&self, store: &GameId) -> &'static [StoreOption] {
        match self.store_player(store) {
            Some(_) => &[StoreOption::SignOut, StoreOption::Remove],
            None => &[StoreOption::Remove],
        }
    }

    pub(super) fn store_scene(&self) -> Scene {
        Scene {
            store: self.stores.page.map(|page| page.store),
            tab: self.store_tab(),
            focus: self.store_focus(),
            option: self.store_option(),
        }
    }

    pub(super) fn read_stores(&self) -> Vec<Effect> {
        let stores = self.library.stores().iter();
        stores.map(|store| read(store.id)).collect()
    }

    /// The console has a store, new or in place of an older version.
    pub(super) fn store_installed(&mut self, program: Game) -> Vec<Effect> {
        let id = program.id;
        self.library.put_store(program);
        vec![read(id)]
    }

    pub(super) fn open_store(&mut self, store: GameId) -> Vec<Effect> {
        self.stores.page = Some(Page {
            store,
            tab: StoreTab::All,
            focus: None,
            place: 0,
        });
        if let Some(kept) = self.stores.known.get_mut(&store)
            && kept.listing != Listing::Asked
        {
            kept.listing = Listing::NotAsked;
        }
        Vec::new()
    }

    pub(super) fn close_store(&mut self) {
        self.stores.page = None;
        self.close_store_options();
    }

    /// Asks the store of the page for the games of the account, once each time that it opens
    /// or that the network comes back.
    pub(super) fn follow_store(&mut self) -> Option<Effect> {
        let connected = self.connected();
        let id = self.stores.page?.store;
        let kept = self.stores.known.get_mut(&id)?;
        if !connected && kept.listing == Listing::Failed(NotListed::Unanswered) {
            kept.listing = Listing::NotAsked;
        }
        if !connected || kept.listing != Listing::NotAsked {
            return None;
        }
        self.ask_for_games(&id)
    }

    /// The saves of the games of stores go there once a game has ended, or once the console is
    /// connected again.
    pub(super) fn send_saves(&mut self) -> Option<Effect> {
        if !self.connected() {
            self.saves_to_send = true;
            return None;
        }
        let waits = !self.saves_to_send || self.session.is_some();
        if waits || self.games_of_stores().is_empty() {
            return None;
        }
        self.saves_to_send = false;
        Some(Effect::Store(Command::SendSaves {
            language: self.language().code().to_owned(),
        }))
    }

    /// Asks the store `id` for the games of the account, unless it is being asked.
    pub(super) fn ask_for_games(&mut self, id: &GameId) -> Option<Effect> {
        let language = self.language().code().to_owned();
        let kept = self.stores.known.get_mut(id)?;
        if kept.listing == Listing::Asked || kept.known.account.is_none() {
            return None;
        }
        kept.listing = Listing::Asked;
        let store = kept.known.store.clone();
        Some(Effect::Store(Command::List { store, language }))
    }

    pub(super) fn store_accept(&self) -> Accepts {
        match self.store_content() {
            Some(StoreContent::Games) => (self.store_game())
                .map(|(offer, standing)| Accepts::Store(StoreAccept::Game(offer.id, standing))),
            Some(StoreContent::NoGames(why)) if why.is_tried_again() => {
                Some(Accepts::Store(StoreAccept::TryAgain))
            }
            Some(StoreContent::SignedOut | StoreContent::NoGames(NotListed::SessionEnded)) => {
                Some(Accepts::Store(StoreAccept::SignIn))
            }
            _ => None,
        }
        .unwrap_or(Accepts::Nothing)
    }

    pub(super) fn act_store(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        let opening = StoreContent::SigningIn(SignInStep::Opening);
        match (action, self.store_accept()) {
            (Act::Back, _) if self.store_content() == Some(opening) => {
                self.give_up_page().into_iter().collect()
            }
            (Act::Back, _) => {
                self.close_store();
                Vec::new()
            }
            (Act::Accept, Accepts::Store(StoreAccept::Game(..))) => self.act_store_game(),
            (Act::Accept, Accepts::Store(StoreAccept::TryAgain)) => {
                if let Some(page) = self.stores.page
                    && let Some(kept) = self.stores.known.get_mut(&page.store)
                {
                    kept.listing = Listing::NotAsked;
                }
                Vec::new()
            }
            (Act::Accept, Accepts::Store(StoreAccept::SignIn)) => {
                self.ask_to_sign_in();
                Vec::new()
            }
            (Act::Accept, _) => Vec::new(),
            (Act::Move(direction), _) => {
                let len = self.store_games().len();
                let next = self
                    .store_focus()
                    .and_then(|from| step_in_grid(from, len, self.home.columns.max(1), direction));
                match next {
                    Some(place) => {
                        self.focus_store_game(place);
                        Vec::new()
                    }
                    None => self.boundary(Some(direction), repeat),
                }
            }
        }
    }

    pub(super) fn focus_store_game(&mut self, place: usize) {
        let focus = self.store_games().get(place).map(|offer| offer.id);
        if let Some(page) = &mut self.stores.page {
            page.focus = focus;
            page.place = place;
        }
    }

    pub(super) fn change_store_tab(&mut self, direction: Direction) -> Vec<Effect> {
        let (tabs, shown) = (self.store_tabs(), self.store_tab());
        let beside = (tabs.iter().position(|&tab| tab == shown)).and_then(|at| match direction {
            Direction::Left => at.checked_sub(1),
            _ => Some(at + 1),
        });
        let Some(&to) = beside.and_then(|at| tabs.get(at)) else {
            self.sound = Some(Sound::Boundary);
            return self.boundary(Some(direction), false);
        };
        if let Some(page) = &mut self.stores.page {
            page.tab = to;
            page.focus = None;
        }
        self.stop_repeat();
        self.sound = self.move_sound(false);
        Vec::new()
    }

    /// Brings the focused game, shows how far it is, or does what the library does with it.
    fn act_store_game(&mut self) -> Vec<Effect> {
        let Some((offer, standing)) = self.store_game() else {
            return Vec::new();
        };
        let Offer { id, game } = offer.clone();
        match standing {
            OfferStanding::Here(game) if self.is_out_of_reach(game) => Vec::new(),
            OfferStanding::Here(game) => {
                self.show_in_home(game);
                self.activate(game)
            }
            OfferStanding::Coming(transfer) => {
                self.show_transfer(transfer);
                Vec::new()
            }
            OfferStanding::Asked => Vec::new(),
            OfferStanding::Older(_) => {
                self.stores.asked.push(id);
                let title = game.title;
                vec![Effect::Store(Command::Update { game: id, title })]
            }
            OfferStanding::NotHere if game.other_store.is_some() => {
                self.tell_store(StoreNotice::NeedsOtherStore(game.title));
                Vec::new()
            }
            OfferStanding::NotHere => {
                let Some(kept) = self.store_kept() else {
                    return Vec::new();
                };
                let bring = Command::Bring {
                    game: InStore {
                        store: kept.known.store.clone(),
                        game: game.id,
                    },
                    title: game.title,
                    cover: game.cover,
                    language: self.language().code().to_owned(),
                    place: self.new_games_place(),
                };
                self.stores.asked.push(id);
                vec![Effect::Store(bring)]
            }
        }
    }

    /// Home shows the tile of `game`, where a launch keeps it.
    fn show_in_home(&mut self, game: usize) {
        self.screen = Screen::HOME;
        let row = self.recent();
        match row.games().iter().position(|&at| at == game) {
            Some(place) => self.home.show_recent(place),
            None => {
                self.home.open_library(LibraryTab::Games);
                self.follow_in_tab(Some(game));
            }
        }
    }

    pub(super) fn act_store_options(
        &mut self,
        focus: StoreOption,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        match action {
            Act::Back => self.close_store_options(),
            Act::Move(direction) => match vertical(self.store_options(), focus, direction) {
                Some(focus) => {
                    if let Some(options) = &mut self.stores.options {
                        options.focus = focus;
                    }
                }
                None => return self.boundary(Some(direction), repeat),
            },
            Act::Accept => match focus {
                StoreOption::SignOut => {
                    let options = self.stores.options.take();
                    let language = self.language().code().to_owned();
                    let kept = options.and_then(|of| self.stores.known.get(&of.store));
                    let store = kept.map(|kept| kept.known.store.clone());
                    let command = store.map(|store| Command::SignOut { store, language });
                    return command.map(Effect::Store).into_iter().collect();
                }
                StoreOption::Remove => {
                    self.screen = Screen::Add {
                        dialog: Some(Dialog::new(Confirm::RemoveStore)),
                    };
                }
            },
        }
        Vec::new()
    }

    pub(super) fn close_store_options(&mut self) {
        self.stores.options = None;
    }

    /// ≡ opens the options of a store on its row, or on its page when no game has the focus,
    /// and closes them.
    pub(super) fn toggle_store_options(&mut self) {
        let store = match self.stores.options {
            Some(_) => None,
            None if matches!(self.store_content(), Some(StoreContent::SigningIn(_))) => None,
            None if self.store_is_shown() && self.store_game().is_none() => {
                self.stores.page.map(|page| page.store)
            }
            None => match self.add_focus() {
                Some(AddRow::Store(store)) => Some(store),
                _ => None,
            },
        };
        self.stores.options = store.and_then(|store| {
            let focus = *self.options_of_store(&store).first()?;
            Some(Options { store, focus })
        });
    }

    /// The transfers of the games of a store, and that of its next version.
    fn transfers_of_store(&self, store: &GameId) -> Vec<TransferId> {
        let is_of_store = |of: InStore| GameId::of_recipe(&of.store) == *store;
        let entries = self.transfers.entries().iter();
        entries
            .filter(|entry| {
                entry.program == Some(*store)
                    || InStore::of(&entry.transfer).is_some_and(is_of_store)
            })
            .map(|entry| entry.transfer.id)
            .collect()
    }

    /// The player confirmed that the store whose options are open goes. Its games stay.
    pub(super) fn remove_store(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let Some(Options { store: id, .. }) = self.stores.options else {
            return Vec::new();
        };
        self.close_store();
        let store = self.stores.known.remove(&id);
        let Some((kept, program)) = store.zip(self.library.take_store(&id)) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        for id in self.transfers_of_store(&id) {
            effects.extend(self.change_transfers(|transfers| transfers.remove(id)));
        }
        self.stores.leaving.push(program);
        self.follow_add_rows();
        effects.push(Effect::Store(Command::Remove {
            store: kept.known.store,
            language: self.language().code().to_owned(),
        }));
        effects
    }

    /// The transfer of a game that was asked for is in the list.
    pub(super) fn store_game_comes(&mut self, id: &GameId) {
        self.stores.asked.retain(|asked| asked != id);
    }

    pub(super) fn store_reported(&mut self, report: Report) -> Vec<Effect> {
        match report {
            Report::Known(id, known) => {
                let signing_in = self.sign_in_is_checked(&id);
                self.store_is_known(id, known, signing_in);
            }
            Report::SignedIn(id, known) => {
                if self.store_is_known(id, known, false) {
                    return self.go_on_signed_in(&id);
                }
            }
            Report::Listed(id, listed) => {
                let Some(kept) = self.stores.known.get_mut(&id) else {
                    return Vec::new();
                };
                let Some(account) = &mut kept.known.account else {
                    return Vec::new();
                };
                match listed {
                    Ok(games) => {
                        account.games = Some(games);
                        kept.listing = Listing::Answered;
                        self.app_updates.answered(&UpdateSource::Store(id));
                        self.app_updates.list_came();
                        return self.go_on_signed_in(&id);
                    }
                    Err(error) => kept.listing = Listing::Failed(NotListed::of(error)),
                }
            }
            Report::NotBrought(id, title, why) => {
                self.store_game_comes(&id);
                self.tell_store(match why {
                    NotBrought::NoRoom => StoreNotice::NoRoom,
                    NotBrought::Failed => StoreNotice::NotBrought(title),
                });
            }
            Report::NotSignedIn(id, error) => {
                if let Some(kept) = self.stores.known.get_mut(&id) {
                    kept.signing_in = false;
                }
                match error {
                    StoreError::Network => self.tell_of_store(&id, StoreNotice::NoAnswer),
                    _ => self.tell_not_signed_in(&id),
                }
            }
            Report::NotSignedOut(id) => self.tell_of_store(&id, StoreNotice::NotSignedOut),
            Report::Removed(id) => self.stores.leaving.retain(|store| store.id != id),
            Report::NotRemoved(id) => {
                let mut leaving = self.stores.leaving.iter();
                if let Some(at) = leaving.position(|store| store.id == id) {
                    let program = self.stores.leaving.remove(at);
                    self.tell_store(StoreNotice::NotRemoved(program.title.clone()));
                    return self.store_installed(program);
                }
            }
        }
        Vec::new()
    }

    /// False when the store `id` was removed meanwhile.
    fn store_is_known(&mut self, id: GameId, known: Known, signing_in: bool) -> bool {
        let is_here = self.library.store(&id).is_some();
        if is_here {
            let kept = Kept {
                known,
                listing: Listing::NotAsked,
                signing_in,
            };
            self.stores.known.insert(id, kept);
        }
        is_here
    }

    /// Whether the store `id` checks what its page gave.
    pub(super) fn sign_in_is_checked(&self, id: &GameId) -> bool {
        let kept = self.stores.known.get(id);
        kept.is_some_and(|kept| kept.signing_in)
    }

    /// The page of the store `id` gave what signs the player in there.
    pub(super) fn send_code(&mut self, id: &GameId, code: String) -> Option<Effect> {
        let profile = self.profiles.current()?;
        let language = self.language().code().to_owned();
        let kept = self.stores.known.get_mut(id)?;
        kept.signing_in = true;
        Some(Effect::Store(Command::SignIn {
            store: kept.known.store.clone(),
            code: Code(code),
            profile,
            language,
        }))
    }

    /// The store `id` knows the player: the transfers that waited for that go on.
    fn go_on_signed_in(&mut self, id: &GameId) -> Vec<Effect> {
        let of_store = self.transfers_of_store(id);
        self.change_transfers(|transfers| {
            let mut orders = Vec::new();
            for id in of_store {
                let entry = transfers.get(id);
                if entry.is_some_and(|of| of.transfer.hold == Some(Hold::Needs(Need::SignIn))) {
                    orders.extend(transfers.resume(id));
                }
            }
            orders
        })
    }

    /// Says something of the store `id`, by its name.
    pub(super) fn tell_of_store(&mut self, id: &GameId, notice: impl Fn(String) -> StoreNotice) {
        if let Some(store) = self.library.store(id) {
            self.tell_store(notice(store.title.clone()));
        }
    }

    fn tell_store(&mut self, notice: StoreNotice) {
        self.notify(NoticeKind::Store(notice), Subject::Store);
    }
}

impl NotListed {
    /// Whether the player can ask again. The console does it by itself once it is connected,
    /// and nothing but signing in changes the third.
    pub fn is_tried_again(self) -> bool {
        matches!(self, Self::Unanswered | Self::Failed)
    }
}

fn read(store: GameId) -> Effect {
    Effect::Store(Command::Read(store))
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::SystemTime;

    use hearth_library::{DifferentSaves, FromStore, StoreGame, StoreSave};

    use super::*;
    use crate::library::Library;
    use crate::library::tests::game;

    pub(in crate::state) const STORE: &str = "org.example.store";

    /// The id of the store's program.
    pub(in crate::state) fn id() -> GameId {
        GameId::of_recipe(STORE)
    }

    /// The game of the store that is on the console.
    pub(in crate::state) fn installed() -> InStore {
        in_store("Here")
    }

    fn in_store(game: &str) -> InStore {
        InStore {
            store: STORE.to_owned(),
            game: game.to_owned(),
        }
    }

    fn offer(name: &str) -> Offer {
        Offer {
            id: in_store(name).id(),
            game: StoreGame {
                id: name.to_owned(),
                title: name.to_owned(),
                version: Some("2".to_owned()),
                cover: None,
                is_playable: true,
                plays_offline: true,
                other_store: None,
                add_ons: Vec::new(),
            },
        }
    }

    /// Two games, the first of which is on the console, in an older version.
    pub(in crate::state) fn offers() -> Arc<[Offer]> {
        ["Here", "Not here"].map(offer).into()
    }

    /// The store is there, with this account, whose games may be known.
    pub(in crate::state) fn known(account: Option<Option<Arc<[Offer]>>>) -> Report {
        Report::Known(id(), kept(account))
    }

    /// The page of the store signed the player in, whose games are not known yet.
    pub(in crate::state) fn signed_in() -> Report {
        Report::SignedIn(id(), kept(Some(None)))
    }

    fn kept(account: Option<Option<Arc<[Offer]>>>) -> Known {
        Known {
            store: STORE.to_owned(),
            account: account.map(|games| Account {
                name: "Player".to_owned(),
                games,
            }),
        }
    }

    /// Of the transfer that brings `game`.
    pub(in crate::state) fn subject(game: &InStore) -> String {
        format!(
            r#"{{"store":"{}","game":"{}","language":"en"}}"#,
            game.store, game.game
        )
    }

    /// Saves of the game that is on the console.
    pub(in crate::state) fn different_saves() -> DifferentSaves {
        DifferentSaves {
            console: SystemTime::UNIX_EPOCH,
            store: StoreSave {
                name: "2".to_owned(),
                written: None,
            },
        }
    }

    /// The store, and the first of its games.
    pub(in crate::state) fn library() -> Result<Library, hearth_games::InvalidGameId> {
        let installed = installed();
        let program = Game {
            id: id(),
            title: "Example store".to_owned(),
            ..game(0)?
        };
        let brought = Game {
            id: installed.id(),
            title: "Here".to_owned(),
            store: Some(FromStore {
                game: installed,
                version: "1".to_owned(),
            }),
            ..game(1)?
        };
        Ok(Library::new(vec![brought], HashMap::new()).with_stores(vec![program]))
    }
}
