//! The part of the view that shows "My devices" (`docs/design/content.md`,
//! "My devices").

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{ShellController, map, maps, unix_ms};
use crate::second_screen::{Browser, BrowserKind};
use crate::state::{AddBlocker, Inviting, Shell};

#[derive(Clone, PartialEq)]
pub struct MyDevicesView {
    second_screen_on: bool,
    devices: Vec<DeviceView>,
    /// The device whose page is open.
    opened: Option<DeviceView>,
    add_blocker: ffi::AddBlocker,
    inviting: ffi::Inviting,
    invitation: Option<InvitationView>,
}

#[derive(Clone, PartialEq)]
struct DeviceView {
    /// Empty until the player gives one.
    name: String,
    kind: ffi::BrowserKind,
    connected: bool,
    last_seen: i64,
}

#[derive(Clone, PartialEq)]
struct InvitationView {
    address: String,
    code: String,
    link: String,
}

impl MyDevicesView {
    pub fn of(shell: &Shell) -> Self {
        let device = |browser: &Browser| DeviceView {
            name: browser.name.clone().unwrap_or_default(),
            kind: match browser.kind {
                BrowserKind::Phone => ffi::BrowserKind::PhoneBrowser,
                BrowserKind::Tablet => ffi::BrowserKind::TabletBrowser,
                BrowserKind::Computer => ffi::BrowserKind::ComputerBrowser,
            },
            connected: shell.is_connected(browser),
            last_seen: unix_ms(browser.last_seen),
        };
        let inviting = shell.inviting();
        Self {
            second_screen_on: shell.second_screen_on(),
            devices: shell.my_devices().iter().map(device).collect(),
            opened: shell.opened_device().map(device),
            add_blocker: match shell.add_blocker() {
                None => ffi::AddBlocker::NoAddBlocker,
                Some(AddBlocker::SecondScreenOff) => ffi::AddBlocker::SecondScreenOff,
                Some(AddBlocker::NoNetwork) => ffi::AddBlocker::NoNetwork,
            },
            inviting: match inviting {
                Some(Inviting::Shows(_)) => ffi::Inviting::ShowsCode,
                Some(Inviting::CodeSpent) => ffi::Inviting::CodeSpent,
                Some(Inviting::Failed) => ffi::Inviting::CannotInvite,
                Some(Inviting::Waits) | None => ffi::Inviting::WaitsForCode,
            },
            invitation: match inviting {
                Some(Inviting::Shows(invitation)) => Some(InvitationView {
                    address: invitation.address.clone(),
                    code: invitation.code.clone(),
                    link: invitation.link(),
                }),
                _ => None,
            },
        }
    }

    /// As it follows `before`: the dialog that removes a device keeps its name
    /// while it fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.opened.is_none() {
            self.opened.clone_from(&before.opened);
        }
        self
    }

    fn invited(&self, part: impl Fn(&InvitationView) -> &str) -> QString {
        QString::from(self.invitation.as_ref().map_or("", part))
    }
}

impl DeviceView {
    fn entries(&self) -> [(&'static str, QVariant); 4] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("kind", QVariant::from(&self.kind.repr)),
            ("connected", QVariant::from(&self.connected)),
            ("lastSeen", QVariant::from(&self.last_seen)),
        ]
    }
}

pub fn add_notice(blocker: AddBlocker) -> ffi::NoticeKind {
    match blocker {
        AddBlocker::SecondScreenOff => ffi::NoticeKind::SecondScreenNeeded,
        AddBlocker::NoNetwork => ffi::NoticeKind::NetworkNeeded,
    }
}

impl ShellController {
    pub(crate) fn second_screen_on(&self) -> bool {
        self.my_devices_view().second_screen_on
    }

    pub(crate) fn my_devices(&self) -> QList<QVariant> {
        maps(
            self.my_devices_view()
                .devices
                .iter()
                .map(DeviceView::entries),
        )
    }

    pub(crate) fn opened_device(&self) -> QMap<QMapPair_QString_QVariant> {
        let opened = self.my_devices_view().opened.as_ref();
        opened.map_or_else(QMap::default, |device| map(device.entries()))
    }

    pub(crate) fn add_blocker(&self) -> ffi::AddBlocker {
        self.my_devices_view().add_blocker
    }

    pub(crate) fn inviting(&self) -> ffi::Inviting {
        self.my_devices_view().inviting
    }

    pub(crate) fn invitation_address(&self) -> QString {
        self.my_devices_view().invited(|shown| &shown.address)
    }

    pub(crate) fn invitation_code(&self) -> QString {
        self.my_devices_view().invited(|shown| &shown.code)
    }

    pub(crate) fn invitation_link(&self) -> QString {
        self.my_devices_view().invited(|shown| &shown.link)
    }
}
