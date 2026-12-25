//! "My devices", in Settings > Network: the browsers that show the second
//! screen of games, the page of each, and the stage that adds one
//! (`docs/design/content.md`, "My devices").

use hearth_design::text_entry::{Charset, Kind, Limit, Request};

use super::{
    Accepts, Confirm, Direction, Effect, NoticeKind, Place, Section, SettingsRow, Shell, Sleep,
    Subject, TextSubject, step_in,
};
use crate::second_screen::{
    Browser, BrowserKind, Command, Event, Fingerprint, Invitation, MAX_NAME, SecondScreen,
};

/// The rows of the page, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MyDevicesRow {
    /// Switches the second screen.
    SecondScreen,
    /// Opens the stage that adds a device, unless something prevents it.
    Add,
    /// One of the devices, by its place.
    Device(usize),
}

/// The rows of the page of a device, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MyDeviceRow {
    /// Asks for another one.
    Name,
    /// Asks to confirm.
    Remove,
}

impl MyDeviceRow {
    pub const ALL: [Self; 2] = [Self::Name, Self::Remove];
}

/// Why no device can be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddBlocker {
    SecondScreenOff,
    NoNetwork,
}

/// What the stage that adds a device shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inviting {
    /// The code is on its way.
    Waits,
    Shows(Invitation),
    /// Too many wrong codes ended it: A asks for another one.
    CodeSpent,
    /// A tries again.
    Failed,
}

#[derive(Debug, Clone, Default)]
pub(super) struct MyDevices {
    pub(super) second_screen: SecondScreen,
    /// The browser that is connected.
    connected: Option<Fingerprint>,
    /// While the stage that adds a device is open.
    inviting: Option<Inviting>,
    /// Those that the service was last told to allow.
    allowed: Vec<Fingerprint>,
}

impl MyDevices {
    pub(super) fn new(second_screen: SecondScreen) -> Self {
        Self {
            second_screen,
            ..Self::default()
        }
    }

    fn browser_mut(&mut self, key: Fingerprint) -> Option<&mut Browser> {
        self.second_screen
            .browsers
            .iter_mut()
            .find(|browser| browser.key == key)
    }

    /// Hashes what tells where the player is.
    #[cfg(test)]
    pub(super) fn hash_place(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        let inviting = self.inviting.as_ref().map(std::mem::discriminant);
        (self.second_screen.on, self.second_screen.browsers.len()).hash(hasher);
        (self.connected, inviting).hash(hasher);
    }
}

impl Shell {
    pub fn second_screen_on(&self) -> bool {
        self.my_devices.second_screen.on
    }

    /// In the order they were added.
    pub fn my_devices(&self) -> &[Browser] {
        &self.my_devices.second_screen.browsers
    }

    pub fn is_connected(&self, browser: &Browser) -> bool {
        self.my_devices.connected == Some(browser.key)
    }

    /// The device whose page is open.
    pub fn opened_device(&self) -> Option<&Browser> {
        match self.settings_screen.place() {
            Place::MyDevice { device, .. } => self.my_devices().get(device),
            _ => None,
        }
    }

    pub fn add_blocker(&self) -> Option<AddBlocker> {
        if !self.second_screen_on() {
            Some(AddBlocker::SecondScreenOff)
        } else if !self.has_network() {
            Some(AddBlocker::NoNetwork)
        } else {
            None
        }
    }

    pub fn inviting(&self) -> Option<&Inviting> {
        self.my_devices.inviting.as_ref()
    }

    fn has_network(&self) -> bool {
        self.networks
            .connections()
            .is_some_and(|connections| connections.any())
    }

    pub(super) fn my_devices_rows(&self) -> Vec<MyDevicesRow> {
        [MyDevicesRow::SecondScreen, MyDevicesRow::Add]
            .into_iter()
            .chain((0..self.my_devices().len()).map(MyDevicesRow::Device))
            .collect()
    }

    pub(super) fn add_device_accepts(&self) -> Accepts {
        match self.inviting() {
            Some(Inviting::CodeSpent | Inviting::Failed) => Accepts::NewCode,
            Some(Inviting::Waits | Inviting::Shows(_)) | None => Accepts::Nothing,
        }
    }

    /// Moves among the rows; false at an end.
    pub(super) fn move_among_my_devices(
        &mut self,
        row: MyDevicesRow,
        direction: Direction,
    ) -> bool {
        if matches!(direction, Direction::Left | Direction::Right) {
            return false;
        }
        step_in(&self.my_devices_rows(), Some(row), direction)
            .inspect(|&row| self.settings_screen.place = Place::MyDevices(row))
            .is_some()
    }

    /// A on a row of the page.
    pub(super) fn act_my_devices(&mut self, row: MyDevicesRow) -> Vec<Effect> {
        self.stop_repeat();
        match row {
            MyDevicesRow::SecondScreen => {
                let on = &mut self.my_devices.second_screen.on;
                *on = !*on;
                return vec![Effect::StoreSettings];
            }
            MyDevicesRow::Add => match self.add_blocker() {
                None => self.settings_screen.place = Place::AddDevice,
                Some(blocker) => self.notify(NoticeKind::CannotAdd(blocker), Subject::Console),
            },
            MyDevicesRow::Device(device) => {
                self.settings_screen.place = Place::MyDevice {
                    device,
                    row: MyDeviceRow::ALL[0],
                };
            }
        }
        Vec::new()
    }

    /// A on the page of a device.
    pub(super) fn act_my_device(&mut self, row: MyDeviceRow) {
        match row {
            MyDeviceRow::Name => {
                let name = self.opened_device().and_then(|device| device.name.clone());
                let request = Request {
                    text: name.unwrap_or_default(),
                    kind: Kind::Name,
                    min_chars: 1,
                    max: Limit::Chars(MAX_NAME),
                    charset: Charset::Any,
                };
                self.ask_text(TextSubject::Name, request, Self::name_device);
            }
            MyDeviceRow::Remove => self.show_settings_dialog(Some(Confirm::RemoveDevice)),
        }
    }

    fn name_device(&mut self, name: Option<String>) -> Vec<Effect> {
        let key = self.opened_device().map(|device| device.key);
        let device = key.and_then(|key| self.my_devices.browser_mut(key));
        match (device, name) {
            (Some(device), Some(name)) => {
                device.name = Some(name);
                vec![Effect::StoreSettings]
            }
            _ => Vec::new(),
        }
    }

    /// The device of the page open goes; the one after it, or else the row
    /// before it, takes the focus.
    pub(super) fn remove_device(&mut self) -> Vec<Effect> {
        self.show_settings_dialog(None);
        let Place::MyDevice { device, .. } = self.settings_screen.place() else {
            return Vec::new();
        };
        let browsers = &mut self.my_devices.second_screen.browsers;
        if device < browsers.len() {
            browsers.remove(device);
        }
        let row = match browsers.len().checked_sub(1) {
            Some(last) => MyDevicesRow::Device(device.min(last)),
            None => MyDevicesRow::Add,
        };
        self.settings_screen.place = Place::MyDevices(row);
        vec![Effect::StoreSettings]
    }

    /// A on the stage that adds a device, where it has a button.
    pub(super) fn ask_new_code(&mut self) -> Vec<Effect> {
        match &mut self.my_devices.inviting {
            Some(inviting @ (Inviting::CodeSpent | Inviting::Failed)) => {
                *inviting = Inviting::Waits;
                vec![Effect::SecondScreen(Command::Invite)]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn second_screen_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Invited(invitation) => self.invited(Inviting::Shows(invitation)),
            Event::InvitationFailed => self.invited(Inviting::Failed),
            Event::CodeSpent => self.invited(Inviting::CodeSpent),
            Event::Added { key, kind, at } => return self.device_added(key, kind, at),
            Event::Connected(key) => self.my_devices.connected = Some(key),
            Event::Left { key, at } => {
                self.my_devices.connected.take_if(|gone| *gone == key);
                if let Some(browser) = self.my_devices.browser_mut(key) {
                    browser.last_seen = at;
                    return vec![Effect::StoreSettings];
                }
            }
        }
        Vec::new()
    }

    fn invited(&mut self, now: Inviting) {
        if let Some(inviting) = &mut self.my_devices.inviting {
            *inviting = now;
        }
    }

    /// The device takes the focus on the page. One that gave its code as the
    /// player left the stage is not added: the service forgets it. One that was
    /// there already keeps its name.
    fn device_added(
        &mut self,
        key: Fingerprint,
        kind: BrowserKind,
        at: std::time::SystemTime,
    ) -> Vec<Effect> {
        if self.my_devices.inviting.is_none() {
            return Vec::new();
        }
        let browsers = &mut self.my_devices.second_screen.browsers;
        let device = match browsers.iter().position(|browser| browser.key == key) {
            Some(device) => device,
            None => {
                browsers.push(Browser {
                    key,
                    kind,
                    name: None,
                    last_seen: at,
                });
                browsers.len() - 1
            }
        };
        self.settings_screen.place = Place::MyDevices(MyDevicesRow::Device(device));
        vec![Effect::StoreSettings]
    }

    /// Follows the pages after anything happened: they close with the row that
    /// opened them, the stage that adds a device with what it needs, and the
    /// service is told what it may do.
    pub(super) fn follow_my_devices(&mut self) -> Vec<Effect> {
        let place = self.settings_screen.place();
        if matches!(
            place,
            Place::MyDevices(_) | Place::MyDevice { .. } | Place::AddDevice
        ) && !self.settings_rows().contains(&SettingsRow::MyDevices)
        {
            self.settings_screen.place = Place::Rows;
            if self.settings_dialog() == Some(Confirm::RemoveDevice) {
                self.show_settings_dialog(None);
            }
        } else if place == Place::AddDevice && self.add_blocker().is_some() {
            self.settings_screen.place = Place::MyDevices(MyDevicesRow::Add);
        }
        let mut commands = Vec::new();
        let allowed: Vec<_> = if self.second_screen_on() && self.has_network() {
            self.my_devices()
                .iter()
                .map(|browser| browser.key)
                .collect()
        } else {
            Vec::new()
        };
        if allowed != self.my_devices.allowed {
            self.my_devices.allowed.clone_from(&allowed);
            commands.push(Command::Allow(allowed));
        }
        let invites = self.settings_open()
            && self.settings_screen.section() == Section::Network
            && self.settings_screen.place() == Place::AddDevice
            && self.sleep != Sleep::Asleep;
        if invites && self.my_devices.inviting.is_none() {
            self.my_devices.inviting = Some(Inviting::Waits);
            commands.push(Command::Invite);
        } else if !invites && self.my_devices.inviting.take().is_some() {
            commands.push(Command::Uninvite);
        }
        commands.into_iter().map(Effect::SecondScreen).collect()
    }
}
