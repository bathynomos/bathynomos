//! The part of the view that shows the catalogues (`docs/design/content.md`,
//! "Catalogues").

use bathynomos_games::GameId;
use bathynomos_library::{Catalogue, CatalogueAddress};
use bathynomos_recipe::{Kind, Listed};
use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::catalogues::NoCatalogue;
use crate::controller::{index, map, maps, optional_index};
use crate::state::{Adding, CatalogueRow, NotAdded, ShelfRow, Shell, name_of, offered};

#[derive(Clone, PartialEq)]
pub struct CataloguesView {
    pub is_open: bool,
    /// Those of the console, then those that the drives offer.
    pub all: Vec<CatalogueView>,
    /// -1 while the list does not show.
    pub focus: i32,
    pub page_is_open: bool,
    /// None until one opens.
    pub page: Option<CatalogueView>,
    pub offers: Vec<OfferView>,
    /// -1 while the page does not show.
    pub page_focus: i32,
    pub added: AddedView,
}

#[derive(Clone, PartialEq)]
pub struct CatalogueView {
    name: String,
    address: String,
    standing: ffi::CatalogueStanding,
    offers: i32,
    /// Whether some of what it offers is in the downloads.
    is_brought: bool,
}

/// A program that a catalogue offers.
#[derive(Clone, PartialEq)]
pub struct OfferView {
    title: String,
    app: bool,
    standing: ffi::OfferStanding,
}

/// The catalogue that the player adds.
#[derive(Clone, PartialEq)]
pub struct AddedView {
    /// Empty while its server has not answered.
    name: String,
    address: String,
    /// The one that the address leads to, if it is another.
    server: String,
    failure: ffi::CatalogueFailure,
}

impl CataloguesView {
    pub fn of(shell: &Shell) -> Self {
        let known = shell.catalogues();
        let offered_ones = shell.offered_catalogues();
        let page = shell.catalogue();
        let offers = page.map_or(&[][..], offered);
        let language = shell.language().code();
        Self {
            is_open: shell.catalogues_open(),
            all: (known.iter())
                .map(|catalogue| CatalogueView::of(shell, catalogue, false))
                .chain(offered_ones.iter().copied().map(CatalogueView::on_a_drive))
                .collect(),
            focus: optional_index(shell.shelf_focus().map(|row| match row {
                ShelfRow::Catalogue(place) => place,
                ShelfRow::Offered(place) => known.len() + place,
                ShelfRow::Add => known.len() + offered_ones.len(),
            })),
            page_is_open: page.is_some(),
            page: page.map(|page| {
                let is_brought = !shell.transfers_from(&page.address).is_empty();
                CatalogueView::of(shell, page, is_brought)
            }),
            offers: offers
                .iter()
                .map(|offer| OfferView {
                    title: offer.title.in_language(language).to_owned(),
                    app: offer.kind == Kind::App,
                    standing: standing(shell, offer),
                })
                .collect(),
            page_focus: optional_index(shell.catalogue_focus().map(|row| match row {
                CatalogueRow::Program(place) => place,
                CatalogueRow::Remove => offers.len(),
            })),
            added: AddedView::of(shell.adding()),
        }
    }

    /// What closes keeps what it showed, to leave with it.
    pub fn after(mut self, before: &Self) -> Self {
        if !self.is_open {
            self.focus = before.focus;
        }
        if !self.page_is_open {
            self.page.clone_from(&before.page);
            self.offers.clone_from(&before.offers);
        }
        if self.added.address.is_empty() {
            self.added.clone_from(&before.added);
        }
        self
    }

    pub fn offers_to_qt(&self) -> QList<QVariant> {
        maps(self.offers.iter().map(|offer| {
            [
                ("title", QVariant::from(&QString::from(&offer.title))),
                ("app", QVariant::from(&offer.app)),
                ("standing", QVariant::from(&offer.standing.repr)),
            ]
        }))
    }
}

impl CatalogueView {
    fn on_a_drive(address: &CatalogueAddress) -> Self {
        Self {
            name: address.to_string(),
            address: address.to_string(),
            standing: ffi::CatalogueStanding::CatalogueOnDrive,
            offers: 0,
            is_brought: false,
        }
    }

    fn of(shell: &Shell, catalogue: &Catalogue, is_brought: bool) -> Self {
        Self {
            name: name_of(catalogue).to_owned(),
            address: catalogue.address.to_string(),
            standing: match catalogue.index {
                Some(_) => ffi::CatalogueStanding::CatalogueAnswered,
                None => no_offers(shell, catalogue),
            },
            offers: index(offered(catalogue).len()),
            is_brought,
        }
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("address", QVariant::from(&QString::from(&self.address))),
            ("standing", QVariant::from(&self.standing.repr)),
            ("offers", QVariant::from(&self.offers)),
            ("brought", QVariant::from(&self.is_brought)),
        ])
    }
}

impl AddedView {
    fn of(adding: Option<&Adding>) -> Self {
        let mut view = Self {
            name: String::new(),
            address: String::new(),
            server: String::new(),
            failure: ffi::CatalogueFailure::NoCatalogueThere,
        };
        match adding {
            None => {}
            Some(Adding::Asking(address)) => view.address = address.to_string(),
            Some(Adding::Found(address, answer)) => {
                view.address = address.to_string();
                if let Some(answer) = answer {
                    view.name.clone_from(&answer.index.name);
                    view.server = answer.other_server.clone().unwrap_or_default();
                }
            }
            Some(Adding::Failed(typed, why)) => {
                view.address.clone_from(typed);
                view.failure = match why {
                    NotAdded::NotConnected => ffi::CatalogueFailure::ConsoleNotConnected,
                    NotAdded::Server(NoCatalogue::Unanswered) => {
                        ffi::CatalogueFailure::CatalogueNotAnswering
                    }
                    NotAdded::Server(NoCatalogue::NotDownloaded) => {
                        ffi::CatalogueFailure::CatalogueNotBrought
                    }
                    NotAdded::Server(NoCatalogue::NotBathynomos) => {
                        ffi::CatalogueFailure::CatalogueOfAnother
                    }
                    NotAdded::Server(NoCatalogue::NeedsNewerBathynomos) => {
                        ffi::CatalogueFailure::CatalogueForNewerBathynomos
                    }
                    NotAdded::NotAnAddress | NotAdded::Server(NoCatalogue::Missing) => {
                        ffi::CatalogueFailure::NoCatalogueThere
                    }
                };
            }
        }
        view
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("address", QVariant::from(&QString::from(&self.address))),
            ("server", QVariant::from(&QString::from(&self.server))),
            ("failure", QVariant::from(&self.failure.repr)),
        ])
    }
}

/// Why nothing is known of what a catalogue offers.
fn no_offers(shell: &Shell, catalogue: &Catalogue) -> ffi::CatalogueStanding {
    match shell.no_offers(catalogue) {
        Some(NoCatalogue::NotBathynomos) => ffi::CatalogueStanding::CatalogueNotBathynomos,
        Some(NoCatalogue::NeedsNewerBathynomos) => ffi::CatalogueStanding::CatalogueTooRecent,
        Some(NoCatalogue::Missing) => ffi::CatalogueStanding::CatalogueNotFound,
        Some(NoCatalogue::NotDownloaded) => ffi::CatalogueStanding::CatalogueNotDownloaded,
        _ if !shell.connected() => ffi::CatalogueStanding::CatalogueWaits,
        Some(NoCatalogue::Unanswered) => ffi::CatalogueStanding::CatalogueSilent,
        None => ffi::CatalogueStanding::CatalogueAsked,
    }
}

/// What the console has of a program that the catalogue of the page offers.
fn standing(shell: &Shell, offer: &Listed) -> ffi::OfferStanding {
    let id = GameId::of_recipe(&offer.id);
    if shell.opening_program() == Some(&offer.id) {
        ffi::OfferStanding::OfferOpening
    } else if shell.is_to_be_installed(&id) {
        ffi::OfferStanding::OfferUnderWay
    } else if shell.is_update(offer) {
        ffi::OfferStanding::OfferUpdate
    } else if shell.has_installed(&id) {
        ffi::OfferStanding::OfferOnConsole
    } else {
        ffi::OfferStanding::Offered
    }
}
