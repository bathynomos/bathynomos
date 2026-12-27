//! The part of the view that shows the drives for games
//! (`docs/design/content.md`, "Storage").

use cxx_qt_lib::{QList, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{
    QVariantMap, ShellController, byte_list, bytes, index, list, map, maps, optional_index,
};
use crate::installation::Disk;
use crate::state::{Confirm, DriveAction, Place, Shell};

#[derive(Clone, PartialEq)]
pub struct DrivesView {
    /// The games whose drive is not connected.
    away: Vec<i32>,
    drives: Vec<DriveView>,
    /// The one whose page shows; -1 for none.
    page: i32,
    /// The one that new games go to; -1 for the console.
    new_games: i32,
    disks: Vec<DiskView>,
    /// The disk that a dialog asks to erase.
    asked: Option<DiskView>,
    /// The drive that a dialog asks to forget: its name and its size.
    forgotten: Option<(String, u64)>,
}

#[derive(Clone, PartialEq)]
struct DriveView {
    /// Empty for a drive that does not say its model, as for a disk.
    name: String,
    size: u64,
    connected: bool,
    /// Whether it is there but cannot be read.
    damaged: bool,
    /// Bytes free, once known.
    free: Option<u64>,
    action: ffi::DriveAction,
    /// The largest first.
    games: Vec<i32>,
    /// What each takes, in bytes.
    games_sizes: Vec<u64>,
}

#[derive(Clone, PartialEq)]
struct DiskView {
    name: String,
    size: u64,
    preparing: bool,
    /// Whether it holds games that this console does not know.
    foreign: bool,
}

impl DrivesView {
    pub fn of(shell: &Shell) -> Self {
        let drives = shell.games_drives();
        Self {
            away: shell
                .library()
                .rows()
                .iter()
                .copied()
                .filter(|&game| shell.missing_drive(game).is_some())
                .map(index)
                .collect(),
            drives: drives
                .iter()
                .map(|drive| (drive, shell.games_on_drive(drive.id)))
                .map(|(drive, games)| DriveView {
                    name: drive.model.clone(),
                    size: drive.size,
                    connected: shell.drive_connected(drive.id),
                    damaged: shell.drive_damaged(drive.id),
                    free: shell.free_on_drive(drive.id),
                    action: match shell.drive_action(drive.id) {
                        None => ffi::DriveAction::NoDriveAction,
                        Some(DriveAction::Eject) => ffi::DriveAction::EjectDrive,
                        Some(DriveAction::Forget) => ffi::DriveAction::ForgetDrive,
                    },
                    games_sizes: games.iter().map(|&game| shell.size_taken(game)).collect(),
                    games: games.into_iter().map(index).collect(),
                })
                .collect(),
            page: match shell.settings_screen().place() {
                Place::GamesDrive { id, .. } => {
                    place_position(shell, bathynomos_library::Place::Drive(id))
                }
                _ => -1,
            },
            new_games: place_position(shell, shell.new_games_place()),
            disks: shell
                .preparable_disks()
                .into_iter()
                .map(|disk| DiskView::of(disk, shell))
                .collect(),
            asked: shell.asked_disk().map(|disk| DiskView::of(disk, shell)),
            forgotten: match shell.settings_dialog() {
                Some(Confirm::ForgetDrive { id }) => drives
                    .iter()
                    .find(|drive| drive.id == id)
                    .map(|drive| (drive.model.clone(), drive.size)),
                _ => None,
            },
        }
    }

    /// As it follows `before`: the page and the dialogs keep what they say while they
    /// fade out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.asked.is_none() {
            self.asked.clone_from(&before.asked);
        }
        if self.forgotten.is_none() {
            self.forgotten.clone_from(&before.forgotten);
        }
        if self.page < 0 && self.drives.len() == before.drives.len() {
            self.page = before.page;
        }
        self
    }
}

/// Of a place for games among the drives; -1 for the console.
pub fn place_position(shell: &Shell, place: bathynomos_library::Place) -> i32 {
    let mut drives = shell.games_drives().iter();
    optional_index(drives.position(|drive| bathynomos_library::Place::Drive(drive.id) == place))
}

impl DriveView {
    fn entries(&self) -> [(&'static str, QVariant); 8] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("size", QVariant::from(&bytes(self.size))),
            ("connected", QVariant::from(&self.connected)),
            ("damaged", QVariant::from(&self.damaged)),
            ("free", QVariant::from(&self.free.map_or(-1.0, bytes))),
            ("action", QVariant::from(&self.action.repr)),
            ("games", QVariant::from(&list(self.games.iter().copied()))),
            ("gamesSizes", QVariant::from(&byte_list(&self.games_sizes))),
        ]
    }
}

impl DiskView {
    fn of(disk: &Disk, shell: &Shell) -> Self {
        Self {
            name: disk.model.clone().unwrap_or_default(),
            size: disk.size,
            preparing: shell.preparing_disk() == Some(disk),
            foreign: shell.holds_foreign_games(disk),
        }
    }

    fn entries(&self) -> [(&'static str, QVariant); 4] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("size", QVariant::from(&bytes(self.size))),
            ("preparing", QVariant::from(&self.preparing)),
            ("foreign", QVariant::from(&self.foreign)),
        ]
    }
}

impl ShellController {
    pub(crate) fn away_games(&self) -> QList<i32> {
        list(self.drives_view().away.iter().copied())
    }

    pub(crate) fn games_drives(&self) -> QList<QVariant> {
        maps(self.drives_view().drives.iter().map(DriveView::entries))
    }

    pub(crate) fn page_drive(&self) -> i32 {
        self.drives_view().page
    }

    pub(crate) fn new_games_drive(&self) -> i32 {
        self.drives_view().new_games
    }

    pub(crate) fn disks(&self) -> QList<QVariant> {
        maps(self.drives_view().disks.iter().map(DiskView::entries))
    }

    pub(crate) fn forgotten_drive(&self) -> QVariantMap {
        let drive = self.drives_view().forgotten.as_ref();
        let entries = |(name, size): &(String, u64)| {
            map([
                ("name", QVariant::from(&QString::from(name.as_str()))),
                ("size", QVariant::from(&bytes(*size))),
            ])
        };
        drive.map(entries).unwrap_or_default()
    }

    pub(crate) fn asked_disk(&self) -> QVariantMap {
        let asked = self.drives_view().asked.as_ref();
        asked.map(|disk| map(disk.entries())).unwrap_or_default()
    }
}
