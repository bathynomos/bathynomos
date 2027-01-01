//! The pages of the catalogues, over the page "Add": the list of those that the player
//! added, one of them, and what adds and removes one (`docs/design/content.md`,
//! "Catalogues").

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bathynomos_design::text_entry::{Charset, Kind, Limit, Request};
use bathynomos_games::GameId;
use bathynomos_library::{Answer, Catalogue, CatalogueAddress, RecipeOrigin, TransferId};
use bathynomos_recipe::Listed as Program;

use super::add::vertical;

use super::{
    Accepts, Act, Confirm, Dialog, Effect, MenuOver, NoticeKind, ScanId, Screen, Shell, Subject,
    TextSubject,
};
use crate::catalogues::{Command, NoCatalogue, NoRecipe, Report};
use crate::engine_downloads;
use crate::importer::Found;
use crate::recipes::{self, Find};

/// A row of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShelfRow {
    /// The catalogue at this place.
    Catalogue(usize),
    /// The one at this place of those that a drive gives the address of.
    Offered(usize),
    Add,
}

/// A row of the page of a catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogueRow {
    /// The program at this place, of those that it offers.
    Program(usize),
    Remove,
}

/// Why no catalogue is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotAdded {
    /// The console has no network.
    NotConnected,
    /// What was typed is not an address.
    NotAnAddress,
    Server(NoCatalogue),
}

/// What the player adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Adding {
    /// Its server is asked.
    Asking(CatalogueAddress),
    /// The player is asked, with what its server answered; that of one from a drive is not
    /// asked without a network.
    Found(CatalogueAddress, Option<Arc<Answer>>),
    /// With what was typed.
    Failed(String, NotAdded),
}

#[derive(Debug, Clone, Default)]
pub(super) struct Catalogues {
    /// By their names.
    all: Vec<Catalogue>,
    /// Those whose servers were asked before any answer, with why none came once it is known.
    asked: BTreeMap<CatalogueAddress, Option<NoCatalogue>>,
    /// How many the player added or removed that the console has yet to keep or forget.
    changing: usize,
    /// The list, while it shows over the page "Add".
    list: Option<List>,
    adding: Option<Adding>,
}

#[derive(Debug, Clone)]
struct List {
    /// The row "Add a catalogue" without one.
    focus: Option<CatalogueAddress>,
    /// The page of the focused catalogue, while it shows.
    page: Option<Page>,
}

#[derive(Debug, Clone, Default)]
struct Page {
    focus: Focus,
    /// The program whose recipe is on its way, by its id.
    opening: Option<(ScanId, String)>,
}

#[derive(Debug, Clone, Default)]
enum Focus {
    #[default]
    First,
    /// By its id.
    Program(String),
    Remove,
}

/// What shows, for the sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Scene {
    list: Option<ShelfRow>,
    page: Option<CatalogueRow>,
}

impl Catalogues {
    /// The catalogue whose page shows.
    fn opened(&self) -> Option<(&Catalogue, &Page)> {
        let list = self.list.as_ref()?;
        let address = list.focus.as_ref()?;
        let catalogue = self.all.iter().find(|one| one.address == *address)?;
        Some((catalogue, list.page.as_ref()?))
    }

    fn page_mut(&mut self) -> Option<&mut Page> {
        self.list.as_mut()?.page.as_mut()
    }
}

/// What a catalogue offers; nothing until its server answered.
pub fn offered(catalogue: &Catalogue) -> &[Program] {
    let index = catalogue.index.as_ref();
    index.map_or(&[], |index| &index.recipes)
}

/// The name of a catalogue, or its address until its server answered.
pub fn name_of(catalogue: &Catalogue) -> &str {
    let index = catalogue.index.as_ref();
    index.map_or(catalogue.address.as_str(), |index| &index.name)
}

impl Shell {
    /// The catalogues that the console has, in the order of the list.
    pub fn catalogues(&self) -> &[Catalogue] {
        &self.catalogues.all
    }

    /// Whether the list of the catalogues shows on the page "Add", or a page over it.
    pub fn catalogues_open(&self) -> bool {
        self.catalogues.list.is_some()
    }

    /// The focused row of the list; none while it does not show.
    pub fn shelf_focus(&self) -> Option<ShelfRow> {
        self.shelf_row()
            .filter(|_| self.catalogues.opened().is_none())
    }

    /// The row of the list that has the focus, or takes it back when the page over it closes.
    pub(super) fn shelf_row(&self) -> Option<ShelfRow> {
        let list = self.catalogues.list.as_ref()?;
        Some(match &list.focus {
            Some(focus) => self.shelf_row_of(focus).unwrap_or(ShelfRow::Add),
            None => ShelfRow::Add,
        })
    }

    fn shelf_row_of(&self, address: &CatalogueAddress) -> Option<ShelfRow> {
        let mut all = self.catalogues.all.iter();
        if let Some(place) = all.position(|one| one.address == *address) {
            return Some(ShelfRow::Catalogue(place));
        }
        let offered = self.offered_catalogues();
        let place = offered.iter().position(|offered| *offered == address)?;
        Some(ShelfRow::Offered(place))
    }

    /// The addresses, on the connected drives, of catalogues that the console lacks.
    pub fn offered_catalogues(&self) -> Vec<&CatalogueAddress> {
        let sources: BTreeSet<_> = self.import.sources().collect();
        let mut offered: Vec<_> = sources.into_iter().collect();
        offered.retain(|address| !self.has_catalogue(address));
        offered
    }

    /// The drives offered the catalogues `before`: focus leaves one that they no longer do for
    /// the row that took its place.
    pub(super) fn follow_offered(&mut self, before: Vec<CatalogueAddress>) {
        let list = self.catalogues.list.as_ref();
        let Some(focus) = list.and_then(|list| list.focus.as_ref()) else {
            return;
        };
        if self.shelf_row_of(focus).is_none() {
            let place = before.iter().position(|address| address == focus);
            let offered = self.offered_catalogues();
            let next = place.and_then(|place| offered.get(place).copied().cloned());
            self.focus_shelf(next);
        }
    }

    pub fn has_catalogue(&self, address: &CatalogueAddress) -> bool {
        self.catalogues
            .all
            .iter()
            .any(|one| one.address == *address)
    }

    /// Why it is not known what a catalogue offers, once its server was asked.
    pub fn no_offers(&self, catalogue: &Catalogue) -> Option<NoCatalogue> {
        (self.catalogues.asked.get(&catalogue.address)).copied()?
    }

    /// The catalogue whose page shows.
    pub fn catalogue(&self) -> Option<&Catalogue> {
        Some(self.catalogues.opened()?.0)
    }

    pub fn catalogue_focus(&self) -> Option<CatalogueRow> {
        let (catalogue, page) = self.catalogues.opened()?;
        let offered = offered(catalogue);
        let place = match &page.focus {
            Focus::First => (!offered.is_empty()).then_some(0),
            Focus::Program(id) => offered.iter().position(|program| program.id == *id),
            Focus::Remove => None,
        };
        Some(place.map_or(CatalogueRow::Remove, CatalogueRow::Program))
    }

    /// The program of the page whose recipe is on its way.
    pub fn opening_program(&self) -> Option<&str> {
        let (_, id) = self.catalogues.opened()?.1.opening.as_ref()?;
        Some(id)
    }

    /// What the player adds, once its address is typed.
    pub fn adding(&self) -> Option<&Adding> {
        self.catalogues.adding.as_ref()
    }

    pub(super) fn catalogues_scene(&self) -> Scene {
        Scene {
            list: self.shelf_focus(),
            page: self.catalogue_focus(),
        }
    }

    /// Opens the list on the catalogue at `focus`. Those whose servers never answered are
    /// asked again.
    pub(super) fn open_catalogues(&mut self, focus: Option<CatalogueAddress>) -> Vec<Effect> {
        self.catalogues.list = Some(List { focus, page: None });
        let all = self.catalogues.all.iter();
        let unknown = all.filter(|one| one.index.is_none());
        let unknown: Vec<_> = unknown.map(|one| one.address.clone()).collect();
        unknown
            .into_iter()
            .filter_map(|address| self.renew_catalogue(address))
            .collect()
    }

    /// Asks the server at `address`, with a network.
    pub(super) fn renew_catalogue(&mut self, address: CatalogueAddress) -> Option<Effect> {
        if !self.connected() {
            return None;
        }
        self.catalogues.asked.insert(address.clone(), None);
        Some(Effect::Catalogue(Command::Renew(address)))
    }

    /// Asks the servers that never answered once there is a network, while the list or the
    /// page of a catalogue shows.
    pub(super) fn follow_catalogues(&mut self) -> Vec<Effect> {
        if !self.connected() {
            let asked = &mut self.catalogues.asked;
            asked.retain(|_, why| !matches!(why, None | Some(NoCatalogue::Unanswered)));
        }
        if !self.catalogues_open() {
            return Vec::new();
        }
        let all = self.catalogues.all.iter();
        let waiting: Vec<_> = all
            .filter(|one| one.index.is_none())
            .map(|one| one.address.clone())
            .filter(|address| !self.catalogues.asked.contains_key(address))
            .collect();
        waiting
            .into_iter()
            .filter_map(|address| self.renew_catalogue(address))
            .collect()
    }

    pub(super) fn close_catalogues(&mut self) {
        self.catalogues.list = None;
    }

    pub(super) fn catalogues_accept(&self) -> Option<Accepts> {
        if let Some(row) = self.shelf_focus() {
            return Some(Accepts::Shelf(row));
        }
        self.catalogue_focus().map(Accepts::Catalogue)
    }

    pub(super) fn act_catalogues(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        match (self.shelf_focus(), self.catalogue_focus()) {
            (Some(row), _) => self.act_shelf(row, action, repeat),
            (None, Some(row)) => self.act_catalogue(row, action, repeat),
            (None, None) => Vec::new(),
        }
    }

    fn act_shelf(&mut self, focus: ShelfRow, action: Act, repeat: bool) -> Vec<Effect> {
        let addresses: Vec<_> = (self.catalogues.all.iter())
            .map(|one| &one.address)
            .chain(self.offered_catalogues())
            .cloned()
            .collect();
        let all = self.catalogues.all.len();
        let rows: Vec<_> = (0..all)
            .map(ShelfRow::Catalogue)
            .chain((all..addresses.len()).map(|place| ShelfRow::Offered(place - all)))
            .chain([ShelfRow::Add])
            .collect();
        match (action, focus) {
            (Act::Back, _) => {
                self.leave_catalogues();
                Vec::new()
            }
            (Act::Accept, ShelfRow::Add) => {
                self.ask_address(String::new());
                Vec::new()
            }
            (Act::Accept, ShelfRow::Catalogue(_)) => self.open_catalogue(),
            (Act::Accept, ShelfRow::Offered(place)) => {
                self.look_at_offered(addresses[all + place].clone())
            }
            (Act::Move(direction), _) => match vertical(&rows, focus, direction) {
                Some(row) => {
                    self.focus_shelf(match row {
                        ShelfRow::Catalogue(place) => Some(addresses[place].clone()),
                        ShelfRow::Offered(place) => Some(addresses[all + place].clone()),
                        ShelfRow::Add => None,
                    });
                    Vec::new()
                }
                None => self.boundary(Some(direction), repeat),
            },
        }
    }

    fn focus_shelf(&mut self, address: Option<CatalogueAddress>) {
        if let Some(list) = &mut self.catalogues.list {
            list.focus = address;
        }
    }

    /// Opens the page of the focused catalogue, whose server is asked again.
    fn open_catalogue(&mut self) -> Vec<Effect> {
        let Some(list) = &mut self.catalogues.list else {
            return Vec::new();
        };
        list.page = Some(Page::default());
        let address = list.focus.clone();
        let renewed = address.and_then(|address| self.renew_catalogue(address));
        renewed.into_iter().collect()
    }

    fn act_catalogue(&mut self, focus: CatalogueRow, action: Act, repeat: bool) -> Vec<Effect> {
        let offered = self.catalogue().map_or(&[][..], offered);
        let rows: Vec<_> = (0..offered.len())
            .map(CatalogueRow::Program)
            .chain([CatalogueRow::Remove])
            .collect();
        match (action, focus) {
            (Act::Back, _) => {
                if let Some(list) = &mut self.catalogues.list {
                    list.page = None;
                }
                Vec::new()
            }
            (Act::Accept, CatalogueRow::Remove) => {
                self.show_catalogue_dialog(Some(Confirm::RemoveCatalogue));
                Vec::new()
            }
            (Act::Accept, CatalogueRow::Program(place)) => {
                let program = offered[place].clone();
                self.open_program(program)
            }
            (Act::Move(direction), _) => match vertical(&rows, focus, direction) {
                Some(row) => {
                    let focus = match row {
                        CatalogueRow::Program(place) => Focus::Program(offered[place].id.clone()),
                        CatalogueRow::Remove => Focus::Remove,
                    };
                    if let Some(page) = self.catalogues.page_mut() {
                        page.focus = focus;
                        // The player went on to something else.
                        page.opening = None;
                    }
                    Vec::new()
                }
                None => self.boundary(Some(direction), repeat),
            },
        }
    }

    /// Asks for the recipe of a program, whose page opens once it is there.
    fn open_program(&mut self, program: Program) -> Vec<Effect> {
        let scan = self.import.next_scan();
        let Some(address) = self.catalogue().map(|one| one.address.clone()) else {
            return Vec::new();
        };
        let Some(page) = self.catalogues.page_mut() else {
            return Vec::new();
        };
        if page.opening.is_some() {
            return Vec::new();
        }
        page.focus = Focus::Program(program.id.clone());
        page.opening = Some((scan, program.id.clone()));
        vec![Effect::Catalogue(Command::Open {
            address,
            listed: program,
            scan,
        })]
    }

    /// Asks for the address of a catalogue, from what was typed before.
    fn ask_address(&mut self, typed: String) {
        let request = Request {
            text: typed,
            kind: Kind::Address,
            min_chars: 1,
            max: Limit::Chars(CatalogueAddress::LIMIT),
            charset: Charset::VisibleAscii,
        };
        self.ask_text(TextSubject::CatalogueAddress, request, |shell, typed| {
            typed.map_or_else(Vec::new, |typed| shell.look_for_catalogue(typed))
        });
    }

    fn look_for_catalogue(&mut self, typed: String) -> Vec<Effect> {
        let Some(address) = CatalogueAddress::parse(&typed) else {
            self.show_adding(Adding::Failed(typed, NotAdded::NotAnAddress));
            return Vec::new();
        };
        if self.has_catalogue(&address) {
            self.focus_shelf(Some(address));
            return self.open_catalogue();
        }
        if !self.connected() {
            self.show_adding(Adding::Failed(typed, NotAdded::NotConnected));
            return Vec::new();
        }
        self.ask_server(address)
    }

    /// A catalogue whose address is on a drive can be added without a network.
    fn look_at_offered(&mut self, address: CatalogueAddress) -> Vec<Effect> {
        if self.connected() {
            return self.ask_server(address);
        }
        self.show_adding(Adding::Found(address, None));
        Vec::new()
    }

    fn ask_server(&mut self, address: CatalogueAddress) -> Vec<Effect> {
        self.show_adding(Adding::Asking(address.clone()));
        vec![Effect::Catalogue(Command::Ask(address))]
    }

    fn show_adding(&mut self, adding: Adding) {
        let dialog = match &adding {
            Adding::Asking(_) => Confirm::AskingCatalogue,
            Adding::Found(..) => Confirm::AddCatalogue,
            Adding::Failed(
                _,
                NotAdded::Server(NoCatalogue::NotBathynomos | NoCatalogue::NeedsNewerBathynomos),
            ) => Confirm::CatalogueRefused,
            Adding::Failed(..) => Confirm::NoCatalogue,
        };
        self.catalogues.adding = Some(adding);
        self.show_catalogue_dialog(Some(dialog));
    }

    fn show_catalogue_dialog(&mut self, confirm: Option<Confirm>) {
        if let Screen::Add { dialog }
        | Screen::QuickAccess {
            over: MenuOver::Add { dialog },
            ..
        } = &mut self.screen
        {
            *dialog = confirm.map(Dialog::new);
        }
    }

    /// What adds a catalogue ends with its dialog, whatever closed it.
    pub(super) fn end_adding_without_dialog(&mut self) -> Option<Effect> {
        let (Screen::Add { dialog }
        | Screen::QuickAccess {
            over: MenuOver::Add { dialog },
            ..
        }) = self.screen
        else {
            return self.stop_adding();
        };
        let shows = dialog.is_some_and(|dialog| dialog.confirm.adds_catalogue());
        if shows { None } else { self.stop_adding() }
    }

    fn stop_adding(&mut self) -> Option<Effect> {
        let adding = self.catalogues.adding.take()?;
        matches!(adding, Adding::Asking(_)).then_some(Effect::Catalogue(Command::StopAsking))
    }

    /// The player adds the catalogue found.
    pub(super) fn add_catalogue(&mut self) -> Vec<Effect> {
        self.show_catalogue_dialog(None);
        let Some(Adding::Found(address, answer)) = self.catalogues.adding.take() else {
            return Vec::new();
        };
        let added = Catalogue {
            address: address.clone(),
            index: answer.as_ref().map(|answer| answer.index.clone()),
        };
        let mut all = self.catalogues.all.clone();
        all.push(added);
        self.catalogues_are(all);
        self.catalogues.changing += 1;
        self.focus_shelf(Some(address.clone()));
        vec![Effect::Catalogue(Command::Add(address, answer))]
    }

    /// "Try again" on the dialog of a catalogue that was not found.
    pub(super) fn retry_catalogue(&mut self) -> Vec<Effect> {
        self.show_catalogue_dialog(None);
        if let Some(Adding::Failed(typed, _)) = self.catalogues.adding.take() {
            self.ask_address(typed);
        }
        Vec::new()
    }

    /// The player confirmed that the catalogue whose page shows goes.
    pub(super) fn remove_catalogue(&mut self) -> Vec<Effect> {
        self.show_catalogue_dialog(None);
        let Some(address) = self.catalogue().map(|one| one.address.clone()) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        for id in self.transfers_from(&address) {
            effects.extend(self.change_transfers(|transfers| transfers.remove(id)));
        }
        let mut all = self.catalogues.all.clone();
        all.retain(|one| one.address != address);
        self.catalogues_are(all);
        self.catalogues.changing += 1;
        effects.push(Effect::Catalogue(Command::Remove(address)));
        effects
    }

    /// The transfers of what the catalogue at `address` offers.
    pub fn transfers_from(&self, address: &CatalogueAddress) -> Vec<TransferId> {
        let origin = RecipeOrigin::Catalogue(address.clone());
        let transfers = self.transfers.entries().iter().map(|entry| &entry.transfer);
        transfers
            .filter(|transfer| {
                let program = recipes::Subject::of(transfer).map(|asked| asked.origin);
                let engine = engine_downloads::Subject::of(transfer).map(|asked| asked.origin);
                program.or(engine).as_ref() == Some(&origin)
            })
            .map(|transfer| transfer.id)
            .collect()
    }

    pub(super) fn catalogue_reported(&mut self, report: Report) -> Vec<Effect> {
        match report {
            // Read before what the player has just changed.
            Report::All(_) if self.catalogues.changing > 0 => {}
            Report::All(all) => self.catalogues_are(all),
            Report::Changed => {
                self.catalogues.changing = self.catalogues.changing.saturating_sub(1);
            }
            Report::Answered(address, answer) => self.catalogue_answered(address, answer),
            Report::Renewed(address) => {
                (self.app_updates).answered(&RecipeOrigin::Catalogue(address));
            }
            Report::NotRenewed(address, why) => {
                if why != NoCatalogue::Unanswered {
                    let origin = RecipeOrigin::Catalogue(address.clone());
                    self.app_updates.answered(&origin);
                }
                let mut all = self.catalogues.all.iter();
                // What another answered before stays.
                if all.any(|one| one.address == address && one.index.is_none()) {
                    self.catalogues.asked.insert(address, Some(why));
                }
            }
            Report::NotAdded => self.notify(NoticeKind::CatalogueNotAdded, Subject::Catalogue),
            Report::Opened(scan, found) => return self.program_opened(scan, found),
            Report::OpenedEngine(scan, found) => self.engine_opened(scan, found),
        }
        Vec::new()
    }

    /// The console now has the catalogues `all`: focus stays on the same, or goes to the one
    /// that took its place.
    fn catalogues_are(&mut self, mut all: Vec<Catalogue>) {
        self.app_updates.catalogues_are(&all);
        all.sort_by_cached_key(|one| (name_of(one).to_lowercase(), one.address.clone()));
        let engine = self.focused_engine();
        let before = std::mem::replace(&mut self.catalogues.all, all);
        self.follow_focused_engine(engine);
        let page_before = self.catalogue_place(&before);
        let all = &self.catalogues.all;
        let asked = &mut self.catalogues.asked;
        asked.retain(|address, _| {
            let mut all = all.iter();
            all.any(|one| one.address == *address && one.index.is_none())
        });
        let focus = self
            .catalogues
            .list
            .as_ref()
            .and_then(|list| list.focus.as_ref());
        let row = focus.and_then(|focus| self.shelf_row_of(focus));
        let all = &self.catalogues.all;
        let Some(list) = &mut self.catalogues.list else {
            return;
        };
        let place = before
            .iter()
            .position(|one| Some(&one.address) == list.focus.as_ref());
        if let Some(place) = place
            && !matches!(row, Some(ShelfRow::Catalogue(_)))
        {
            // The same one may still be on a drive.
            if row.is_none() {
                let next = all.get(place).or(all.last());
                list.focus = next.map(|next| next.address.clone());
            }
            if list.page.take().is_some() {
                self.show_catalogue_dialog(None);
            }
            return;
        }
        // Another program takes the place of one that is no longer offered.
        let gone = matches!(self.catalogue_focus(), Some(CatalogueRow::Remove));
        if let (true, Some(place)) = (gone, page_before) {
            let programs = self.catalogue().map_or(&[][..], offered);
            let next = programs.get(place).or(programs.last());
            let focus = next.map_or(Focus::First, |next| Focus::Program(next.id.clone()));
            if let Some(page) = self.catalogues.page_mut() {
                page.focus = focus;
            }
        }
    }

    /// Where the focused program of the page was among those that its catalogue of `before`
    /// offered.
    fn catalogue_place(&self, before: &[Catalogue]) -> Option<usize> {
        let list = self.catalogues.list.as_ref()?;
        let Focus::Program(id) = &list.page.as_ref()?.focus else {
            return None;
        };
        let address = list.focus.as_ref()?;
        let catalogue = before.iter().find(|one| one.address == *address)?;
        let mut offered = offered(catalogue).iter();
        offered.position(|program| program.id == *id)
    }

    fn catalogue_answered(
        &mut self,
        address: CatalogueAddress,
        answer: Result<Arc<Answer>, NoCatalogue>,
    ) {
        if self.adding() != Some(&Adding::Asking(address.clone())) {
            return;
        }
        self.show_adding(match answer {
            Ok(answer) => Adding::Found(address, Some(answer)),
            Err(why) => Adding::Failed(address.to_string(), NotAdded::Server(why)),
        });
    }

    /// The recipe of the program that the player opened came, or not. It opens no page under
    /// what shows over that of the catalogue meanwhile.
    fn program_opened(&mut self, scan: ScanId, found: Result<Arc<Found>, NoRecipe>) -> Vec<Effect> {
        let shows = self.add_is_in_front();
        let Some(page) = self.catalogues.page_mut() else {
            return Vec::new();
        };
        if page.opening.take_if(|(asked, _)| *asked == scan).is_none() || !shows {
            return Vec::new();
        }
        match found {
            Ok(found) => self.open_recipe_over_add(Find { found, position: 0 }),
            Err(why) => {
                self.notify(NoticeKind::NoRecipe(why), Subject::Catalogue);
                Vec::new()
            }
        }
    }

    /// The name of the catalogue at `address`; the address of one that was removed.
    pub fn catalogue_name(&self, address: &CatalogueAddress) -> String {
        let mut all = self.catalogues.all.iter();
        let known = all.find(|one| one.address == *address);
        known.map_or(address.as_str(), name_of).to_owned()
    }

    /// Whether the console has an older version of `program`, which came from the catalogue
    /// whose page shows.
    pub fn is_update(&self, program: &Program) -> bool {
        let Some(catalogue) = self.catalogue() else {
            return false;
        };
        let origin = RecipeOrigin::Catalogue(catalogue.address.clone());
        self.has_older(&GameId::of_recipe(&program.id), &origin, program.revision)
    }
}
