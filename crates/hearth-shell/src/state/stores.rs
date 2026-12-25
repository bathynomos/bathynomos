//! The page of a store, over the page "Add": the games of the account, and what is done with
//! the store itself (`docs/design/content.md`, "Stores").

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use hearth_design::sounds::Sound;
use hearth_games::GameId;
use hearth_library::{Game, InStore, StoreError, TransferId};

use super::add::vertical;
use super::home::step_in_grid;
use super::{
    Accepts, Act, Confirm, Dialog, Direction, Effect, LibraryTab, NoticeKind, Screen, Shell,
    Subject,
};
use crate::stores::{Account, Command, Known, NotBrought, Offer, Report};

/// A tab of the page. The second one shows while it holds a game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StoreTab {
    #[default]
    All,
    OnConsole,
}

/// What the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreContent {
    /// Nobody is signed in.
    SignedOut,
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
    NotSignedOut(String),
    NotRemoved(String),
}

#[derive(Debug, Clone, Default)]
pub(super) struct Stores {
    /// By the ids of their programs.
    known: BTreeMap<GameId, Kept>,
    page: Option<Page>,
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
    /// The focus of the options, while they are open.
    option: Option<StoreOption>,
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
    const ALL: [Self; 2] = [Self::All, Self::OnConsole];
}

impl Shell {
    /// Whether the page of a store is open, under the list of the transfers or not.
    pub fn store_open(&self) -> bool {
        self.stores.page.is_some()
    }

    /// Whether it takes the presses, with its options over it or not.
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
        self.stores.page?;
        let Some(kept) = self.store_kept() else {
            return Some(StoreContent::Waiting);
        };
        Some(match &kept.known.account {
            None => StoreContent::SignedOut,
            Some(account) if account.games.is_some() => StoreContent::Games,
            Some(_) => self
                .store_not_listed()
                .map_or(StoreContent::Waiting, StoreContent::NoGames),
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
        if offers.any(|offer| here.contains_key(&offer.id)) {
            &StoreTab::ALL
        } else {
            &StoreTab::ALL[..1]
        }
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
        }
    }

    /// The places, in the tab, of the games that the console has something of, and what.
    pub fn store_standings(&self) -> Vec<(usize, OfferStanding)> {
        let asked = self.stores.asked.iter();
        let mut known: HashMap<_, _> = asked.map(|id| (*id, OfferStanding::Asked)).collect();
        known.extend(self.transfers.entries().iter().filter_map(|entry| {
            let coming = OfferStanding::Coming(entry.transfer.id);
            Some((entry.program?, coming))
        }));
        let here = self.games_of_stores().into_iter();
        known.extend(here.map(|(id, at)| (id, OfferStanding::Here(at))));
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
        if let Some(game) = self.library.position(id) {
            return OfferStanding::Here(game);
        }
        let mut transfers = self.transfers.entries().iter();
        match transfers.find(|entry| entry.program == Some(*id)) {
            Some(entry) => OfferStanding::Coming(entry.transfer.id),
            None if self.stores.asked.contains(id) => OfferStanding::Asked,
            None => OfferStanding::NotHere,
        }
    }

    /// The focused entry of the options, while they are open.
    pub fn store_option(&self) -> Option<StoreOption> {
        let option = self.stores.page?.option?;
        let options = self.store_options();
        Some(option)
            .filter(|option| options.contains(option))
            .or(options.first().copied())
    }

    pub fn store_options(&self) -> &'static [StoreOption] {
        match self.store_account() {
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
            option: None,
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
    }

    /// Asks the store of the page for the games of the account, once each time that it opens
    /// or that the network comes back.
    pub(super) fn follow_store(&mut self) -> Option<Effect> {
        let connected = self.connected();
        let language = self.language().code().to_owned();
        let kept = self.stores.known.get_mut(&self.stores.page?.store)?;
        if !connected && kept.listing == Listing::Failed(NotListed::Unanswered) {
            kept.listing = Listing::NotAsked;
        }
        if !connected || kept.listing != Listing::NotAsked || kept.known.account.is_none() {
            return None;
        }
        kept.listing = Listing::Asked;
        let store = kept.known.store.clone();
        Some(Effect::Store(Command::List { store, language }))
    }

    pub(super) fn store_accept(&self) -> Accepts {
        if let Some(option) = self.store_option() {
            return Accepts::Store(StoreAccept::Option(option));
        }
        match self.store_content() {
            Some(StoreContent::Games) => (self.store_game())
                .map(|(offer, standing)| Accepts::Store(StoreAccept::Game(offer.id, standing))),
            Some(StoreContent::NoGames(why)) if why.is_tried_again() => {
                Some(Accepts::Store(StoreAccept::TryAgain))
            }
            _ => None,
        }
        .unwrap_or(Accepts::Nothing)
    }

    pub(super) fn act_store(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        if let Some(option) = self.store_option() {
            return self.act_store_options(option, action, repeat);
        }
        match (action, self.store_accept()) {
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
        let to = match direction {
            Direction::Left => StoreTab::All,
            _ => StoreTab::OnConsole,
        };
        if self.store_tab() == to || !self.store_tabs().contains(&to) {
            self.sound = Some(Sound::Boundary);
            return self.boundary(Some(direction), false);
        }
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

    fn act_store_options(&mut self, option: StoreOption, action: Act, repeat: bool) -> Vec<Effect> {
        match action {
            Act::Back => self.set_store_option(None),
            Act::Move(direction) => match vertical(self.store_options(), option, direction) {
                Some(option) => self.set_store_option(Some(option)),
                None => return self.boundary(Some(direction), repeat),
            },
            Act::Accept => match option {
                StoreOption::SignOut => {
                    self.set_store_option(None);
                    let language = self.language().code().to_owned();
                    let store = self.store_kept().map(|kept| kept.known.store.clone());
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
        self.set_store_option(None);
    }

    fn set_store_option(&mut self, option: Option<StoreOption>) {
        if let Some(page) = &mut self.stores.page {
            page.option = option;
        }
    }

    /// ≡ opens the options of the store over its page, and closes them. False elsewhere.
    pub(super) fn toggle_store_options(&mut self) -> bool {
        if !self.add_is_in_front() || !self.store_is_shown() {
            return false;
        }
        let first = self.store_options().first().copied();
        let option = match self.store_option() {
            Some(_) => None,
            None => first,
        };
        self.set_store_option(option);
        true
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

    /// The player confirmed that the store of the page goes. Its games stay.
    pub(super) fn remove_store(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let Some(page) = self.stores.page.take() else {
            return Vec::new();
        };
        let store = self.stores.known.remove(&page.store);
        let Some((kept, program)) = store.zip(self.library.take_store(&page.store)) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        for id in self.transfers_of_store(&page.store) {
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
                // It may have been removed meanwhile.
                if self.library.store(&id).is_some() {
                    let listing = Listing::NotAsked;
                    self.stores.known.insert(id, Kept { known, listing });
                }
            }
            Report::Listed(id, listed) => {
                let Some(kept) = self.stores.known.get_mut(&id) else {
                    return Vec::new();
                };
                let Some(account) = &mut kept.known.account else {
                    return Vec::new();
                };
                kept.listing = match listed {
                    Ok(games) => {
                        account.games = Some(games);
                        Listing::Answered
                    }
                    Err(error) => Listing::Failed(NotListed::of(error)),
                };
            }
            Report::NotBrought(id, title, why) => {
                self.store_game_comes(&id);
                self.tell_store(match why {
                    NotBrought::NoRoom => StoreNotice::NoRoom,
                    NotBrought::Failed => StoreNotice::NotBrought(title),
                });
            }
            Report::NotSignedOut(id) => {
                if let Some(store) = self.library.store(&id) {
                    self.tell_store(StoreNotice::NotSignedOut(store.title.clone()));
                }
            }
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

    fn tell_store(&mut self, notice: StoreNotice) {
        self.notify(NoticeKind::Store(notice), Subject::Store);
    }
}

impl NotListed {
    /// Whether the player can ask again. The console does it by itself once it is connected,
    /// and nothing but a new session changes the third.
    pub fn is_tried_again(self) -> bool {
        matches!(self, Self::Unanswered | Self::Failed)
    }
}

fn read(store: GameId) -> Effect {
    Effect::Store(Command::Read(store))
}

#[cfg(test)]
pub(super) mod tests {
    use hearth_library::StoreGame;

    use super::*;
    use crate::library::Library;
    use crate::library::tests::game;

    pub(in crate::state) const STORE: &str = "org.example.store";

    /// The id of the store's program.
    pub(in crate::state) fn id() -> GameId {
        GameId::of_recipe(STORE)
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
                version: None,
                cover: None,
                is_playable: true,
                plays_offline: true,
                other_store: None,
                add_ons: Vec::new(),
            },
        }
    }

    /// Two games, the first of which is on the console.
    pub(in crate::state) fn offers() -> Arc<[Offer]> {
        ["Here", "Not here"].map(offer).into()
    }

    /// The store is there, with this account, whose games may be known.
    pub(in crate::state) fn known(account: Option<Option<Arc<[Offer]>>>) -> Report {
        let account = account.map(|games| Account {
            name: "Player".to_owned(),
            games,
        });
        let store = STORE.to_owned();
        Report::Known(id(), Known { store, account })
    }

    /// Of the transfer that brings `game`.
    pub(in crate::state) fn subject(game: &InStore) -> String {
        format!(
            r#"{{"store":"{}","game":"{}","language":"en"}}"#,
            game.store, game.game
        )
    }

    /// The store, and the first of its games.
    pub(in crate::state) fn library() -> Result<Library, hearth_games::InvalidGameId> {
        let installed = in_store("Here");
        let program = Game {
            id: id(),
            title: "Example store".to_owned(),
            ..game(0)?
        };
        let brought = Game {
            id: installed.id(),
            title: "Here".to_owned(),
            store: Some(installed),
            ..game(1)?
        };
        Ok(Library::new(vec![brought], HashMap::new()).with_stores(vec![program]))
    }
}
