//! The service among the devices of its home: it speaks to them over the network, brings the
//! games that they send and wait for, and is paired when the terminal asks for it.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bathynomos_peer::{
    BookKeeper, Device, DeviceKind, Digits, Event, GameKey, Introduction, KeyError, Network, Node,
    NodeSettings, PORT, PairingFailure, Part, PublicKey, Services, StoreError, StoreResult,
    TransferFailure, TransferState, TransportError,
};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::books::Books;
use crate::settings::Name;
use crate::store::HomeStore;

/// How long the devices have to hear that the service leaves the network.
const LEAVING: Duration = Duration::from_secs(3);

/// Where the service listens, and what it says of itself.
#[derive(Clone, Debug)]
pub struct Place {
    pub name: Name,
    pub address: SocketAddr,
    /// Whether it looks for the others on the local network, and lets itself be found.
    pub is_announced: bool,
    /// The addresses it answers besides those of the network of the home.
    pub allowed: Vec<Network>,
}

impl Place {
    /// On every address of the machine, at the port of the devices.
    pub fn everywhere(name: Name, allowed: Vec<Network>) -> Self {
        // A machine without IPv6 has no socket for both.
        let both = IpAddr::from(Ipv6Addr::UNSPECIFIED);
        let has_both = UdpSocket::bind((both, 0)).is_ok();
        let ip = if has_both {
            both
        } else {
            Ipv4Addr::UNSPECIFIED.into()
        };
        Self {
            name,
            address: SocketAddr::new(ip, PORT),
            is_announced: true,
            allowed,
        }
    }
}

/// Why the service is on the network no more.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Network(#[from] TransportError),
    #[error("cannot read what the service is to the others: {0}")]
    Store(#[from] StoreError),
    #[error(transparent)]
    Key(#[from] KeyError),
}

/// What the terminal hears of a pairing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
    /// The device of this name shows these digits too, if nobody is in between.
    Compare {
        digits: Digits,
        name: String,
    },
    Paired {
        name: String,
    },
    Failed(PairingFailure),
    /// The device cannot be kept.
    NotKept,
}

/// What the rest of the service asks of the network.
enum Order {
    /// The list of devices changed here.
    DevicesChanged,
    /// The games of the service changed.
    GamesChanged,
    Pair(DeviceKind, Box<dyn Fn(Step) + Send>),
    /// The person at the terminal compared the digits.
    Answer {
        digits: Digits,
        are_the_same: bool,
    },
    EndPairing,
}

/// The service on the network. Clones speak of the same one.
#[derive(Clone)]
pub struct Member {
    orders: mpsc::UnboundedSender<Order>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    port: Option<u16>,
    online: BTreeSet<PublicKey>,
}

impl Member {
    /// The member, and the work that has it on the network until it is dropped or fails.
    pub fn new(store: Arc<HomeStore>, books: Option<Arc<Books>>, place: Place) -> (Self, Work) {
        let (sender, orders) = mpsc::unbounded_channel();
        let member = Self {
            orders: sender,
            state: Arc::default(),
        };
        let work = Work {
            store,
            given: Arc::new(Given { books }),
            place,
            orders,
            state: member.state.clone(),
            pairing: None,
            fetched: BTreeSet::new(),
            failed: BTreeSet::new(),
        };
        (member, work)
    }

    /// The port on which the service listens, once it does.
    pub fn port(&self) -> Option<u16> {
        self.state().port
    }

    /// The devices that are connected.
    pub fn online(&self) -> BTreeSet<PublicKey> {
        self.state().online.clone()
    }

    pub fn devices_changed(&self) {
        self.order(Order::DevicesChanged);
    }

    pub fn games_changed(&self) {
        self.order(Order::GamesChanged);
    }

    /// Lets a device of this kind find the service to add it. `hear` is told what comes of it, and ends
    /// with any step but [`Step::Compare`].
    pub fn pair(&self, kind: DeviceKind, hear: impl Fn(Step) + Send + 'static) {
        self.order(Order::Pair(kind, Box::new(hear)));
    }

    pub fn answer_pairing(&self, digits: Digits, are_the_same: bool) {
        self.order(Order::Answer {
            digits,
            are_the_same,
        });
    }

    pub fn end_pairing(&self) {
        self.order(Order::EndPairing);
    }

    fn order(&self, order: Order) {
        // Nobody is left to hear it once the service stops.
        let _ = self.orders.send(order);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

/// A panic elsewhere leaves nothing half done here.
fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the service gives besides what its store holds. None of its programs answers those of the
/// consoles.
struct Given {
    books: Option<Arc<Books>>,
}

impl Services for Given {
    fn answer(&self, _from: &PublicKey, _service: &str, _body: &str) -> Option<String> {
        None
    }

    fn books(&self) -> Option<&dyn BookKeeper> {
        self.books.as_deref().map(|books| books as &dyn BookKeeper)
    }
}

struct Pairing {
    /// What the person at the terminal adds.
    kind: DeviceKind,
    hear: Box<dyn Fn(Step) + Send>,
    /// Who shows digits.
    with: Option<Introduction>,
}

/// What a [`Member`] does on the network.
pub struct Work {
    store: Arc<HomeStore>,
    given: Arc<Given>,
    place: Place,
    orders: mpsc::UnboundedReceiver<Order>,
    state: Arc<Mutex<State>>,
    pairing: Option<Pairing>,
    /// The games being brought here.
    fetched: BTreeSet<GameKey>,
    /// Those that could not be, until the games of a device change.
    failed: BTreeSet<GameKey>,
}

impl Work {
    /// Stays on the network until `stop` ends, then says goodbye. A service that its home
    /// takes out begins again, as a new one that can be paired.
    pub async fn run(mut self, stop: impl Future<Output = ()>) -> Result<(), Error> {
        let mut stop = std::pin::pin!(stop);
        loop {
            // A stop may have come between hearing of it and this.
            if self.store.is_removed() {
                self.leave_home().await?;
            }
            let (node, events) = self.start().await?;
            let port = node.port();
            lock(&self.state).port = Some(port);
            info!(port, "on the network of the home");
            if port != self.place.address.port() {
                warn!("another program has the port {}", self.place.address.port());
            }
            let is_stopped = tokio::select! {
                () = &mut stop => true,
                () = self.follow(&node, events) => false,
            };
            if tokio::time::timeout(LEAVING, node.stop()).await.is_err() {
                warn!("the service is slow to leave the network");
            }
            *lock(&self.state) = State::default();
            if is_stopped {
                return Ok(());
            }
            self.fetched.clear();
            self.failed.clear();
            self.leave_home().await?;
        }
    }

    async fn leave_home(&self) -> StoreResult<()> {
        self.store(HomeStore::leave_home).await?;
        warn!(
            "the service was taken out of its home. It keeps what it has, and can be paired again"
        );
        Ok(())
    }

    async fn start(&self) -> Result<(Node, mpsc::UnboundedReceiver<Event>), Error> {
        let keys = self.store(HomeStore::keys).await?;
        let name = self.place.name.as_str();
        let settings = NodeSettings {
            introduction: Introduction::new(
                &keys.identity,
                &keys.transport,
                DeviceKind::HomeService,
                name,
            ),
            transport: keys.transport,
            address: self.place.address,
            is_announced: self.place.is_announced,
            allowed: self.place.allowed.clone(),
        };
        Ok(Node::start(settings, self.store.clone(), self.given.clone()).await?)
    }

    /// Runs `call`, which blocks, on the store.
    async fn store<T: Send + 'static>(
        &self,
        call: impl FnOnce(&HomeStore) -> StoreResult<T> + Send + 'static,
    ) -> StoreResult<T> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || call(&store))
            .await
            .unwrap_or_else(|error| Err(StoreError::Other(error.to_string())))
    }

    /// Returns once the service is out of its home.
    async fn follow(&mut self, node: &Node, mut events: mpsc::UnboundedReceiver<Event>) {
        self.fetch(node).await;
        if let Some(pairing) = &mut self.pairing {
            // It was asked for while the service left its former home.
            pairing.with = None;
            node.open_pairing();
        }
        loop {
            tokio::select! {
                Some(event) = events.recv() => {
                    if self.happened(node, event).await {
                        return;
                    }
                }
                Some(order) = self.orders.recv() => self.obey(node, order),
                else => return std::future::pending().await,
            }
        }
    }

    fn obey(&mut self, node: &Node, order: Order) {
        match order {
            Order::DevicesChanged => node.devices_changed(),
            Order::GamesChanged => node.changed(),
            Order::Pair(kind, hear) => {
                self.pairing = Some(Pairing {
                    kind,
                    hear,
                    with: None,
                });
                node.open_pairing();
            }
            Order::Answer {
                digits,
                are_the_same,
            } => node.answer_pairing(digits, are_the_same),
            Order::EndPairing => self.end_pairing(node),
        }
    }

    fn end_pairing(&mut self, node: &Node) {
        self.pairing = None;
        node.close_pairing();
    }

    /// True once the service is out of its home.
    async fn happened(&mut self, node: &Node, event: Event) -> bool {
        if let Event::Learnt(part) = &event {
            debug!(?part, "a device told something new");
        }
        match event {
            Event::Compare { digits, with } => self.compare(node, digits, *with),
            Event::Paired {
                with, transport, ..
            } => self.paired(node, *with, transport).await,
            Event::PairingFailed(why) => self.pairing_failed(node, why),
            Event::Online { device, .. } => {
                lock(&self.state).online.insert(device);
                info!(name = self.name_of(&device), "a device is connected");
                self.fetch(node).await;
            }
            Event::Offline { device } => {
                lock(&self.state).online.remove(&device);
                info!(name = self.name_of(&device), "a device left");
                self.fetch(node).await;
            }
            Event::RemovedFromHome { .. } => return true,
            Event::Learnt(Part::Devices) => {
                if self.store.is_removed() {
                    return true;
                }
                self.fetch(node).await;
            }
            Event::Learnt(part @ (Part::Games | Part::Wanted)) => {
                if part == Part::Games {
                    self.failed.clear();
                }
                self.fetch(node).await;
            }
            Event::Transfer { game, state } => self.moved(node, game, &state).await,
            Event::Candidates(_) | Event::Learnt(_) | Event::SavesArriving { .. } => {}
        }
        false
    }

    fn name_of(&self, key: &PublicKey) -> String {
        let devices = self.store.home_devices().into_iter();
        let mut names = devices.map(|known| known.device);
        names
            .find(|device| device.key == *key)
            .map_or_else(|| key.to_string(), |device| device.name)
    }

    fn compare(&mut self, node: &Node, digits: Digits, with: Introduction) {
        let Some(pairing) = &mut self.pairing else {
            return;
        };
        if with.kind != pairing.kind {
            // Not the one that is awaited, which can still come.
            return node.answer_pairing(digits, false);
        }
        let step = Step::Compare {
            digits,
            name: with.name.clone(),
        };
        pairing.with = Some(with);
        self.say(node, step);
    }

    /// An attempt that nobody was shown is not the one that is awaited.
    fn pairing_failed(&mut self, node: &Node, why: PairingFailure) {
        let is_shown = (self.pairing.as_ref()).is_some_and(|pairing| pairing.with.is_some());
        if is_shown || why == PairingFailure::SameKey {
            self.say(node, Step::Failed(why));
        }
    }

    async fn paired(&mut self, node: &Node, with: Introduction, transport: PublicKey) {
        // The person at the terminal may have given it up meanwhile.
        let is_awaited = |pairing: &Pairing| pairing.with.as_ref() == Some(&with);
        if !self.pairing.as_ref().is_some_and(is_awaited) {
            return;
        }
        let (name, kind) = (with.name.clone(), with.kind);
        let device = Device {
            key: with.key,
            transport,
            proof: with.proof,
            kind: with.kind,
            name: with.name,
            version: 1,
        };
        match self.store(move |store| store.pair_with(&device)).await {
            Ok(()) => {
                info!(name, ?kind, "paired");
                node.devices_changed();
                self.say(node, Step::Paired { name });
            }
            Err(error) => {
                error!(%error, "a device cannot be kept");
                self.say(node, Step::NotKept);
            }
        }
    }

    fn say(&mut self, node: &Node, step: Step) {
        let is_over = !matches!(step, Step::Compare { .. });
        if let Some(pairing) = &self.pairing {
            (pairing.hear)(step);
        }
        if is_over {
            self.end_pairing(node);
        }
    }

    /// Brings the games that are to come here. One that waits for a console which is connected
    /// is left to that console: it gets the game from where it is.
    async fn fetch(&mut self, node: &Node) {
        let awaited = match self.store(HomeStore::awaited).await {
            Ok(awaited) => awaited,
            Err(error) => {
                error!(%error, "cannot read which games are awaited");
                return;
            }
        };
        let online = lock(&self.state).online.clone();
        let (now, later): (BTreeSet<_>, BTreeSet<_>) = {
            let (now, later): (Vec<_>, Vec<_>) = awaited.into_iter().partition(|awaited| {
                let is_needed = awaited.is_sent || !awaited.wanted_by.is_subset(&online);
                is_needed && !self.failed.contains(&awaited.game)
            });
            let games = |awaited: Vec<crate::store::Awaited>| {
                awaited.into_iter().map(|awaited| awaited.game).collect()
            };
            (games(now), games(later))
        };
        for game in self.fetched.difference(&now) {
            // What came of one that waits stays for the next time.
            node.stop_fetching(game, !later.contains(game));
        }
        for game in now.difference(&self.fetched) {
            node.fetch(game.clone(), None);
        }
        self.fetched = now;
    }

    async fn moved(&mut self, node: &Node, game: GameKey, state: &TransferState) {
        match state {
            TransferState::Done => {
                info!(game = %game.game, "a game came");
                self.fetched.remove(&game);
            }
            TransferState::Failed(why) => {
                warn!(game = %game.game, ?why, "a game does not come");
                self.fetched.remove(&game);
                self.failed.insert(game.clone());
                if *why != TransferFailure::NoRoom {
                    // Its console sends it again if its player wants to.
                    node.stop_fetching(&game, true);
                }
            }
            TransferState::Waiting | TransferState::Copying { .. } | TransferState::Installing => {}
        }
    }
}
