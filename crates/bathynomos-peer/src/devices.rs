//! The devices of a home: a list that each of its consoles holds whole, and that has no
//! master ([ADR 0070](../../../docs/adr/0070-one-home-of-paired-devices.md#the-devices-of-a-home)).
//!
//! An entry adds a device and a removal takes one out for ever. Each is a [`Statement`]
//! signed by the device that made it. Two devices that meet give each other all they hold,
//! and the list is what follows from all the statements, in whatever order they came:
//!
//! - an entry counts while the console that signed it is in. A device that no console still in
//!   vouches for is [set aside](DeviceList::undecided) and has no right, until one signs its
//!   entry again or removes it. So nothing that a removed device signs brings another in,
//!   before its removal or after;
//! - a removal counts when a console or a home service that ever was in signed it, even one
//!   that was removed since: two consoles that removed each other are both out;
//! - a console that alone removed the one that had added it stays, in the place of that one.
//!
//! The entries of removed devices stay in the list, since they lead to the devices they added.
//! A device signs the entries of those it was paired with itself, and begins from these. The
//! home service and the applications do so too, but their entries count for themselves alone.

use std::collections::{BTreeMap, BTreeSet};

use bathynomos_id::is_bidi_format;
use serde::{Deserialize, Serialize};

use crate::key::{PublicKey, SecretKey, Signature};
use crate::pairing::Proof;

/// Entries that a list holds at most, far above what a home needs. With the limits below, a
/// full list fits in one request: a stolen console that fills it keeps no removal away.
pub const MAX_ENTRIES: usize = 512;

/// Removals of one device that a list holds at most. One is enough to remove it, and two say
/// that several devices did. Each device keeps its own beside them.
const MAX_REMOVERS: usize = 4;

/// Bytes of the text of an entry, and of a removal, at most.
const MAX_ENTRY: usize = 1024;
const MAX_REMOVAL: usize = 256;

/// Characters of the name of a device at most.
pub const MAX_DEVICE_NAME: usize = 32;

/// What a device is, as the player decided on the console that added it. Its rights follow.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceKind {
    Console,
    HomeService,
    /// A phone, a tablet, an e-reader or a computer that runs an application.
    Application,
    /// One that a newer version knows. It is passed on, and has no rights here.
    #[serde(other)]
    Unknown,
}

impl DeviceKind {
    /// Whether it holds the whole list and exchanges saves and games.
    pub fn is_keeper(self) -> bool {
        matches!(self, Self::Console | Self::HomeService)
    }
}

/// A device of the home.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Device {
    /// The key that names the device, and that signs its statements.
    pub key: PublicKey,
    /// The key by which it proves itself on the network. The program that faces the network
    /// holds this one alone.
    pub transport: PublicKey,
    /// As the [`Introduction`](crate::Introduction) of the device gave it, so that whoever
    /// writes its entry can give it no other transport key.
    pub proof: Proof,
    pub kind: DeviceKind,
    pub name: String,
    /// Grows each time the entry of the device is written again.
    pub version: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
struct RemovedDevice {
    key: PublicKey,
}

/// A text and who signed it. The text is kept as it came, so that what a newer version adds
/// to it is passed on.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct Statement {
    pub by: PublicKey,
    pub body: String,
    pub signature: Signature,
}

const ENTRY: &str = "entry";
const REMOVAL: &str = "removal";

impl Statement {
    pub(crate) fn sign(
        key: &SecretKey,
        context: &str,
        said: &impl Serialize,
    ) -> Result<Self, ListError> {
        let body = serde_json::to_string(said).map_err(|_| ListError::Invalid)?;
        Ok(Self {
            by: key.public(),
            signature: key.sign(context, body.as_bytes()),
            body,
        })
    }

    /// What it says, if it was signed for the use `context` and has `limit` bytes at most.
    pub(crate) fn read<'a, T: Deserialize<'a>>(&'a self, context: &str, limit: usize) -> Option<T> {
        if self.body.len() > limit
            || !self
                .by
                .verifies(context, self.body.as_bytes(), &self.signature)
        {
            return None;
        }
        serde_json::from_str(&self.body).ok()
    }
}

/// All that a list holds, as two devices give it to each other and as it is stored.
#[derive(Clone, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub struct Statements {
    pub entries: Vec<Statement>,
    pub removals: Vec<Statement>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum ListError {
    #[error("not the entry of a device")]
    Invalid,
    #[error("this device was removed, and comes back only with a new key")]
    Removed,
    #[error("no such device in the home")]
    Unknown,
    #[error("the list of devices is full")]
    Full,
}

/// What a list learnt from another.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Changes {
    pub added: Vec<Device>,
    pub removed: Vec<Device>,
    /// The devices that are now of another kind, which another console said.
    pub of_another_kind: Vec<Device>,
    /// Whether anything is to be stored, and passed on.
    pub changed: bool,
}

/// The entries of one device: the last that each device signed for each kind. One that says
/// another kind replaces none, so that what a device could do is known for ever, and a removal
/// that it signed then counts everywhere.
type Entries = BTreeMap<(PublicKey, DeviceKind), Entry>;

#[derive(Clone, Debug)]
struct Entry {
    device: Device,
    statement: Statement,
}

impl Entry {
    /// Which of two entries by the same device is the last.
    fn order(&self) -> (u32, Signature) {
        (self.device.version, self.statement.signature)
    }
}

/// The devices of the home, as one of them knows them.
#[derive(Clone, Debug)]
pub struct DeviceList {
    own: PublicKey,
    entries: BTreeMap<PublicKey, Entries>,
    /// Each removed device, with the removals of it by who signed them.
    removals: BTreeMap<PublicKey, BTreeMap<PublicKey, Statement>>,
    /// The devices in, this one included, and the present entry of each device that ever was:
    /// what follows from the statements.
    vouched: BTreeSet<PublicKey>,
    present: BTreeMap<PublicKey, Device>,
    /// Whether these two follow from the statements held now.
    is_settled: bool,
}

impl DeviceList {
    /// The list of the device `own`, which knows no other yet.
    pub fn new(own: PublicKey) -> Self {
        Self {
            own,
            entries: BTreeMap::new(),
            removals: BTreeMap::new(),
            vouched: BTreeSet::from([own]),
            present: BTreeMap::new(),
            is_settled: true,
        }
    }

    /// The list that the device stored. What is damaged is left out.
    pub fn restore(own: PublicKey, stored: Statements) -> Self {
        let mut list = Self::new(own);
        // Everything stored was accepted when it came.
        for statement in stored.entries {
            if let Some(device) = read_entry(&statement) {
                list.insert(device, statement);
            }
        }
        for statement in stored.removals {
            if let Some(key) = read_removal(&statement) {
                list.insert_removal(key, statement);
            }
        }
        list.settle();
        list.limit_removals();
        list
    }

    /// Everything the list holds.
    pub fn statements(&self) -> Statements {
        self.statements_about(|_| true)
    }

    /// What a device that is neither a console nor a home service may know: the consoles and
    /// the home services.
    pub fn statements_for_applications(&self) -> Statements {
        self.statements_about(|key| *key == self.own || self.was_ever(key, DeviceKind::is_keeper))
    }

    fn statements_about(&self, is_told: impl Fn(&PublicKey) -> bool) -> Statements {
        Statements {
            entries: self
                .entries
                .iter()
                .filter(|(key, _)| is_told(key))
                .flat_map(|(_, entries)| entries.values())
                .map(|entry| entry.statement.clone())
                .collect(),
            removals: self
                .removals
                .iter()
                .filter(|(key, _)| is_told(key))
                .flat_map(|(_, removals)| removals.values())
                .cloned()
                .collect(),
        }
    }

    pub fn own(&self) -> PublicKey {
        self.own
    }

    /// The other devices of the home, those set aside left out.
    pub fn devices(&self) -> impl Iterator<Item = &Device> {
        self.known()
            .filter(|device| self.vouched.contains(&device.key))
    }

    /// The device of the home that proves itself with `transport`.
    pub fn by_transport(&self, transport: &PublicKey) -> Option<&Device> {
        self.devices().find(|device| device.transport == *transport)
    }

    pub fn device(&self, key: &PublicKey) -> Option<&Device> {
        self.devices().find(|device| device.key == *key)
    }

    /// The devices that nobody still in vouches for, each with those that had added it.
    /// Nothing is exchanged with them until a console [keeps](Self::keep) or
    /// [removes](Self::remove) them.
    pub fn undecided(&self) -> impl Iterator<Item = (&Device, Vec<&Device>)> {
        self.known()
            .filter(|device| self.is_undecided(&device.key))
            .map(|device| (device, self.added_by(&device.key)))
    }

    /// The devices that would be set aside without `key`.
    pub fn depending_on(&self, key: &PublicKey) -> impl Iterator<Item = &Device> {
        let mut without = self.clone();
        // Never kept: only who would be out of the list counts here.
        without.removals.entry(*key).or_default();
        without.is_settled = false;
        without.settle();
        let key = *key;
        self.devices()
            .filter(move |device| device.key != key && !without.vouched.contains(&device.key))
    }

    /// Whether the device of this key was removed.
    pub fn is_removed(&self, key: &PublicKey) -> bool {
        self.removals.contains_key(key)
    }

    /// The transport keys of the devices that were removed, but for one that a device still in
    /// has: an entry that lies must not shut out another device.
    pub fn removed_transports(&self) -> impl Iterator<Item = PublicKey> {
        self.known()
            .filter(|device| {
                self.is_removed(&device.key) && self.by_transport(&device.transport).is_none()
            })
            .map(|device| device.transport)
    }

    /// The entry of this device, once another one added it.
    pub fn own_entry(&self) -> Option<&Device> {
        self.present.get(&self.own)
    }

    /// Adds a device that was just paired, or writes the entry of one again. The player
    /// confirmed it on this device.
    pub fn add(&mut self, key: &SecretKey, device: &Device) -> Result<Device, ListError> {
        if device.key == self.own {
            return Err(ListError::Invalid);
        }
        self.write(key, device)
    }

    /// Gives another name to a device of the home, or to this one, for every device. The entry
    /// that a device signs of itself lets nobody in.
    pub fn rename(
        &mut self,
        key: &SecretKey,
        device: &PublicKey,
        name: String,
    ) -> Result<Device, ListError> {
        let known = self.present.get(device).ok_or(ListError::Unknown)?;
        let renamed = Device {
            name,
            ..known.clone()
        };
        self.write(key, &renamed)
    }

    fn write(&mut self, key: &SecretKey, device: &Device) -> Result<Device, ListError> {
        let has_a_removed_key = self
            .removed_transports()
            .any(|transport| transport == device.transport);
        if self.is_removed(&device.key) || has_a_removed_key {
            return Err(ListError::Removed);
        }
        if key.public() != self.own || !is_valid(device) {
            return Err(ListError::Invalid);
        }
        // A console that was removed or set aside may have written any version.
        let version = self
            .entries
            .get(&device.key)
            .into_iter()
            .flatten()
            .filter(|((by, _), _)| self.vouched.contains(by))
            .map(|(_, entry)| entry.device.version.saturating_add(1))
            .max()
            .unwrap_or(1);
        let device = Device {
            version,
            ..device.clone()
        };
        let statement = Statement::sign(key, ENTRY, &device)?;
        if !self.make_room(&device, &statement.by) {
            return Err(ListError::Full);
        }
        self.insert(device.clone(), statement);
        self.settle();
        Ok(device)
    }

    /// Keeps a device whose entry nobody still in had signed.
    pub fn keep(&mut self, key: &SecretKey, device: &PublicKey) -> Result<Device, ListError> {
        let device = self
            .known()
            .find(|known| known.key == *device)
            .cloned()
            .ok_or(ListError::Unknown)?;
        self.add(key, &device)
    }

    /// Takes a device out of the home for ever. The device itself does so to leave.
    pub fn remove(&mut self, key: &SecretKey, device: &PublicKey) -> Result<(), ListError> {
        if key.public() != self.own {
            return Err(ListError::Invalid);
        }
        if *device != self.own && !self.entries.contains_key(device) {
            return Err(ListError::Unknown);
        }
        let statement = Statement::sign(key, REMOVAL, &RemovedDevice { key: *device })?;
        self.insert_removal(*device, statement);
        self.settle();
        self.limit_removals();
        Ok(())
    }

    /// Takes in what another device of the home holds.
    pub fn merge(&mut self, received: &Statements) -> Changes {
        let before: BTreeMap<PublicKey, Device> =
            self.devices().map(|d| (d.key, d.clone())).collect();

        // An entry can lead to the signer of one that comes before it. What no console signed
        // costs no check of a signature.
        let mut changed = false;
        let mut waiting: Vec<&Statement> = received
            .entries
            .iter()
            .take(MAX_ENTRIES)
            .filter(|statement| !self.holds_entry(statement))
            .collect();
        loop {
            let (accepted, refused): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|entry| {
                entry.by == self.own || self.was_ever(&entry.by, |kind| kind == DeviceKind::Console)
            });
            waiting = refused;
            if accepted.is_empty() {
                break;
            }
            for statement in accepted {
                if let Some(device) = read_entry(statement)
                    && self.make_room(&device, &statement.by)
                {
                    changed |= self.insert(device, statement.clone());
                }
            }
        }
        let mut removals = BTreeSet::new();
        for statement in received
            .removals
            .iter()
            .take((MAX_REMOVERS + 1) * (MAX_ENTRIES + 1))
            .filter(|statement| !self.holds_removal(statement))
            .collect::<Vec<_>>()
        {
            if let Some(key) = read_removal(statement)
                && (key == self.own || self.entries.contains_key(&key))
                && self.may_remove(&statement.by, &key)
                && self.insert_removal(key, statement.clone())
            {
                removals.insert((key, statement.by));
            }
        }
        if changed || !removals.is_empty() {
            self.settle();
            for dropped in self.limit_removals() {
                removals.remove(&dropped);
            }
            changed |= !removals.is_empty();
        }

        let after: BTreeMap<PublicKey, Device> =
            self.devices().map(|d| (d.key, d.clone())).collect();
        let of_another_kind = after
            .values()
            .filter(|device| {
                before
                    .get(&device.key)
                    .is_some_and(|known| known.kind != device.kind)
            })
            .cloned()
            .collect();
        Changes {
            of_another_kind,
            added: difference(&after, &before),
            removed: difference(&before, &after)
                .into_iter()
                .filter(|device| self.is_removed(&device.key))
                .collect(),
            changed,
        }
    }

    /// The present entry of every device that ever was in the home, but for this one.
    fn known(&self) -> impl Iterator<Item = &Device> {
        self.present
            .values()
            .filter(|device| device.key != self.own)
    }

    /// Those that signed an entry of a device.
    fn added_by(&self, key: &PublicKey) -> Vec<&Device> {
        self.known()
            .filter(|device| device.key != *key)
            .filter(|device| {
                self.entries
                    .get(key)
                    .is_some_and(|entries| is_signed_by(entries, &device.key))
            })
            .collect()
    }

    fn is_undecided(&self, key: &PublicKey) -> bool {
        !self.is_removed(key) && !self.vouched.contains(key)
    }

    /// Works out who is in, and what each device is. Both only depend on the statements held,
    /// so that two devices that hold the same agree.
    fn settle(&mut self) {
        if self.is_settled {
            return;
        }
        self.is_settled = true;
        // An entry counts by who signed it, whose own kind an entry says: what devices are is
        // first read from the last word of every console, then from those of consoles in.
        let said: BTreeSet<PublicKey> = self
            .entries
            .iter()
            .filter(|(_, entries)| {
                last_words(entries).any(|entry| entry.device.kind == DeviceKind::Console)
            })
            .map(|(key, _)| *key)
            .collect();
        let present = self.presented(&self.reached(|key| said.contains(key)));
        let vouched = self.reached(|key| {
            present
                .get(key)
                .is_some_and(|device| device.kind == DeviceKind::Console)
        });
        self.present = self.presented(&vouched);
        self.vouched = vouched;
    }

    /// The entry of each device that counts: the last of those that a device of `vouched`
    /// signed, or else of the others.
    fn presented(&self, vouched: &BTreeSet<PublicKey>) -> BTreeMap<PublicKey, Device> {
        self.entries
            .iter()
            .filter_map(|(key, entries)| {
                let ((_, _), entry) = entries.iter().max_by_key(|((by, _), entry)| {
                    (vouched.contains(by), !self.is_removed(by), entry.order())
                })?;
                Some((*key, entry.device.clone()))
            })
            .collect()
    }

    /// The devices in, from this one: those that a console in added, and those that stay in
    /// the place of the one that had added them. `is_console` says which may add others.
    fn reached(&self, is_console: impl Fn(&PublicKey) -> bool) -> BTreeSet<PublicKey> {
        // Those that were removed count here for the devices that take their place.
        let mut reached = BTreeSet::from([self.own]);
        let is_in = |key: &PublicKey| *key == self.own || !self.is_removed(key);
        let may_add = |key: &PublicKey| *key == self.own || is_console(key);
        let mut added_by: BTreeMap<PublicKey, Vec<PublicKey>> = BTreeMap::new();
        for (key, entries) in &self.entries {
            for (by, _) in entries.keys() {
                added_by.entry(*by).or_default().push(*key);
            }
        }
        let mut next = vec![self.own];
        while let Some(by) = next.pop() {
            if !may_add(&by) {
                continue;
            }
            let successor = self.sole_remover(&by);
            for key in added_by.get(&by).into_iter().flatten() {
                if (is_in(&by) || successor == Some(*key)) && reached.insert(*key) {
                    next.push(*key);
                }
            }
        }
        reached.retain(is_in);
        reached
    }

    /// The device that alone removed `removed`. If that one had added it, its player has just
    /// decided there who stays, so it is not asked about. Where two did, one may be a thief's:
    /// the player says which.
    fn sole_remover(&self, removed: &PublicKey) -> Option<PublicKey> {
        let mut removers = self
            .removals
            .get(removed)?
            .keys()
            .filter(|by| *by != removed);
        let remover = *removers.next()?;
        removers.next().is_none().then_some(remover)
    }

    /// Whether the removal of `device` signed by `key` counts: a device may leave, and
    /// consoles and home services remove others, even once they are out themselves.
    fn may_remove(&self, key: &PublicKey, device: &PublicKey) -> bool {
        key == device || *key == self.own || self.was_ever(key, DeviceKind::is_keeper)
    }

    /// Whether an entry ever said that a device is of such a kind.
    fn was_ever(&self, key: &PublicKey, is_such: impl Fn(DeviceKind) -> bool) -> bool {
        self.entries
            .get(key)
            .is_some_and(|entries| entries.keys().any(|(_, kind)| is_such(*kind)))
    }

    fn holds_entry(&self, statement: &Statement) -> bool {
        self.entries
            .values()
            .flat_map(BTreeMap::values)
            .any(|entry| entry.statement == *statement)
    }

    fn holds_removal(&self, statement: &Statement) -> bool {
        self.removals
            .values()
            .any(|removals| removals.get(&statement.by) == Some(statement))
    }

    /// Whether an entry of `device` signed by `by` fits. In a full list, one signed by a console
    /// in takes the place of one signed by no such console, about whichever device: whoever
    /// filled it and was removed keeps nobody out.
    fn make_room(&mut self, device: &Device, by: &PublicKey) -> bool {
        let replaces = self
            .entries
            .get(&device.key)
            .is_some_and(|entries| entries.contains_key(&(*by, device.kind)));
        let held: usize = self.entries.values().map(BTreeMap::len).sum();
        if replaces || held < MAX_ENTRIES {
            return true;
        }
        self.settle();
        if !self.may_add(by) {
            return false;
        }
        let Some((key, place)) = self.least_needed(&device.key) else {
            return false;
        };
        if let Some(entries) = self.entries.get_mut(&key) {
            self.is_settled = false;
            entries.remove(&place);
            if entries.is_empty() {
                self.entries.remove(&key);
                // Without its entry, the removal of a device tells the others nothing.
                self.removals.remove(&key);
            }
        }
        true
    }

    /// An entry that says nothing the home needs, other than those of the device `except`.
    fn least_needed(&self, except: &PublicKey) -> Option<(PublicKey, (PublicKey, DeviceKind))> {
        // The removals of devices of the home count elsewhere only with the entries of those
        // that signed them.
        let removers: BTreeSet<&PublicKey> = self
            .removals
            .iter()
            .filter(|(key, _)| self.was_added(key))
            .flat_map(|(_, removals)| removals.keys())
            .collect();
        self.entries
            .iter()
            .filter(|(key, _)| *key != except)
            .find_map(|(key, entries)| {
                let kept = if self.was_added(key) {
                    None
                } else if self.vouched.contains(key) {
                    // It stays in the place of the one that had added it.
                    return None;
                } else {
                    self.last_trace(key, entries, removers.contains(key))
                };
                let place = entries
                    .keys()
                    .find(|(by, kind)| !self.may_add(by) && kept != Some((*by, *kind)))?;
                Some((*key, *place))
            })
    }

    /// The entry to keep of a device that no console in added: one is enough for its removal by
    /// a console in to last, or for a removal that it signed itself to count, if a device of the
    /// home had added it.
    fn last_trace(
        &self,
        key: &PublicKey,
        entries: &Entries,
        is_remover: bool,
    ) -> Option<(PublicKey, DeviceKind)> {
        let last = |is_meant: &dyn Fn(&(PublicKey, DeviceKind)) -> bool| {
            entries
                .iter()
                .filter(|(place, _)| is_meant(place))
                .max_by_key(|(_, entry)| entry.order())
                .map(|(place, _)| *place)
        };
        let counts = |(by, kind): &(PublicKey, DeviceKind)| kind.is_keeper() && self.was_added(by);
        if is_remover && let Some(place) = last(&counts) {
            return Some(place);
        }
        let is_removed_here = self
            .removals
            .get(key)
            .is_some_and(|removals| removals.keys().any(|by| self.may_add(by)));
        is_removed_here.then(|| last(&|_| true)).flatten()
    }

    /// Whether a console in, or this device, signed an entry of `key`. The devices of the home
    /// are so, those removed since included.
    fn was_added(&self, key: &PublicKey) -> bool {
        *key == self.own
            || self
                .entries
                .get(key)
                .is_some_and(|entries| entries.keys().any(|(by, _)| self.may_add(by)))
    }

    /// Whether the entries that `by` signs count here.
    fn may_add(&self, by: &PublicKey) -> bool {
        let is_console = |device: &Device| device.kind == DeviceKind::Console;
        *by == self.own || self.vouched.contains(by) && self.present.get(by).is_some_and(is_console)
    }

    /// Puts an entry in the place of an older one of the same device by the same signer.
    /// False when the one that is there stays.
    fn insert(&mut self, device: Device, statement: Statement) -> bool {
        let entries = self.entries.entry(device.key).or_default();
        let place = (statement.by, device.kind);
        let entry = Entry { device, statement };
        if entries
            .get(&place)
            .is_some_and(|held| held.order() >= entry.order())
        {
            return false;
        }
        entries.insert(place, entry);
        self.is_settled = false;
        true
    }

    /// Adds a removal of the device `key`, unless the signer already has one here. Of two, which
    /// one stays does not depend on the order in which they came: otherwise two devices could
    /// give each other theirs for ever.
    fn insert_removal(&mut self, key: PublicKey, statement: Statement) -> bool {
        let removals = self.removals.entry(key).or_default();
        if removals
            .get(&statement.by)
            .is_some_and(|held| held.signature >= statement.signature)
        {
            return false;
        }
        removals.insert(statement.by, statement);
        self.is_settled = false;
        true
    }

    /// Drops the removals of a device beyond [`MAX_REMOVERS`], and returns each as the device
    /// removed and who signed it. The others may not know the friends of a removed device, and
    /// take no removal from them: those that a device of the home signed stay first. This
    /// device never drops its own, which it alone may be able to tell, so two lists can differ
    /// in the removals of one device, never in who is in.
    fn limit_removals(&mut self) -> Vec<(PublicKey, PublicKey)> {
        let mut dropped = Vec::new();
        for (key, removals) in &self.removals {
            let mut others: Vec<_> = removals.keys().filter(|by| **by != self.own).collect();
            if others.len() > MAX_REMOVERS {
                others.sort_by_cached_key(|by| (!self.was_added(by), **by));
                dropped.extend(others[MAX_REMOVERS..].iter().map(|by| (*key, **by)));
            }
        }
        for (key, by) in &dropped {
            if let Some(removals) = self.removals.get_mut(key) {
                removals.remove(by);
            }
        }
        dropped
    }
}

/// The last entry of each device that signed one, whatever kind it says.
fn last_words(entries: &Entries) -> impl Iterator<Item = &Entry> {
    let mut last: BTreeMap<PublicKey, &Entry> = BTreeMap::new();
    for ((by, _), entry) in entries {
        let held = last.entry(*by).or_insert(entry);
        if held.order() < entry.order() {
            *held = entry;
        }
    }
    last.into_values()
}

fn is_signed_by(entries: &Entries, by: &PublicKey) -> bool {
    entries.keys().any(|(signer, _)| signer == by)
}

/// The devices of `these` that `others` does not have.
fn difference(
    these: &BTreeMap<PublicKey, Device>,
    others: &BTreeMap<PublicKey, Device>,
) -> Vec<Device> {
    these
        .iter()
        .filter(|(key, _)| !others.contains_key(key))
        .map(|(_, device)| device.clone())
        .collect()
}

fn read_entry(statement: &Statement) -> Option<Device> {
    statement.read(ENTRY, MAX_ENTRY).filter(is_valid)
}

fn read_removal(statement: &Statement) -> Option<PublicKey> {
    let removed: RemovedDevice = statement.read(REMOVAL, MAX_REMOVAL)?;
    Some(removed.key)
}

fn is_valid(device: &Device) -> bool {
    is_device_name(&device.name) && device.proof.joins(&device.key, &device.transport)
}

/// Whether a device can have this name: it shows on the other consoles.
pub fn is_device_name(name: &str) -> bool {
    (1..=MAX_DEVICE_NAME).contains(&name.chars().count())
        && name.trim() == name
        && !name.contains(|c: char| c.is_control() || is_bidi_format(c))
}

#[cfg(test)]
mod tests;
