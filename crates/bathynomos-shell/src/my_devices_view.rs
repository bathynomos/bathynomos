//! The part of the view that shows the devices of the home, and the stage that adds one
//! (`docs/design/content.md`, "My devices").

use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QStringList, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{ProfileView, map, maps, optional_index, unix_ms};
use crate::home_devices::{
    AddAs, DeviceKind, NotAdded, Player, PlayerAnswer, PlaysOn, Removed, Seen, UnknownPlayer,
};
use crate::state::{
    AddingChoice, AddingStep, DeviceRow, DeviceStanding, DevicesPlace, DevicesRow, RemovalRow,
    Shell,
};

#[derive(Clone, PartialEq)]
pub struct MyDevicesView {
    rows: Vec<RowView>,
    removed: Vec<Removed>,
    pub device: DeviceView,
    pub device_rows: Vec<ffi::HomeDeviceAction>,
    /// Those that it had added, on the page that asks which stay.
    added: Vec<AddedView>,
    pub adding: AddingView,
    choices: Vec<ChoiceView>,
    pub player: PlayerView,
    answers: Vec<AnswerView>,
    /// Which pages show: what closes keeps what it showed, to leave with it.
    device_is_open: bool,
    adding_is_open: bool,
    player_is_open: bool,
}

/// A row of the page, with what it shows of what it opens.
#[derive(Clone, PartialEq)]
struct RowView {
    row: ffi::HomeRow,
    device: DeviceView,
    player: Option<PlayerView>,
    is_on: bool,
}

#[derive(Clone, PartialEq, Default)]
pub struct DeviceView {
    name: String,
    /// In milliseconds since the Unix epoch; 0 for now, and none when it never answered.
    seen: Option<i64>,
    is_server: bool,
    is_undecided: bool,
    is_friend: bool,
    /// The name of the one that added it; empty for this console.
    added_by: String,
}

#[derive(Clone, PartialEq)]
struct AddedView {
    device: DeviceView,
    stays: bool,
}

#[derive(Clone, PartialEq)]
pub struct AddingView {
    step: ffi::AddingDeviceStep,
    /// Of the device at the other end, or its address until it answers.
    name: String,
    is_server: bool,
    digits: String,
    failure: ffi::AddingDeviceFailure,
}

#[derive(Clone, PartialEq)]
struct ChoiceView {
    choice: ffi::AddingDeviceChoice,
    /// Of the device found.
    name: String,
}

#[derive(Clone, PartialEq, Default)]
pub struct PlayerView {
    profile: Option<ProfileView>,
    /// The name of their console; empty for this one.
    plays_here: bool,
    /// The name of their console; empty for this one, or when nothing tells which it is.
    plays_on: String,
}

#[derive(Clone, PartialEq)]
struct AnswerView {
    answer: ffi::UnknownPlayerAnswer,
    /// The player that they are.
    same: Option<ProfileView>,
}

impl MyDevicesView {
    pub fn of(shell: &Shell) -> Self {
        let place = shell.devices_place();
        let device = match place {
            Some(DevicesPlace::Device(id, _) | DevicesPlace::Removing(id, _)) => Some(id),
            _ => None,
        };
        let player = match place {
            Some(DevicesPlace::Player(id, _)) => shell.unknown_player(id),
            _ => None,
        };
        let step = shell.adding_device();
        Self {
            rows: (shell.devices_rows().into_iter())
                .map(|row| RowView::of(shell, row))
                .collect(),
            removed: shell.home_devices().removed.clone(),
            device: device.map_or_else(DeviceView::default, |id| {
                DeviceView::of(shell, DevicesRow::Device(id))
            }),
            device_rows: device.map_or_else(Vec::new, |id| {
                shell.device_rows(id).iter().copied().map(action).collect()
            }),
            added: device.map_or_else(Vec::new, |id| {
                let added = shell.added_by(id).into_iter();
                added
                    .map(|(device, stays)| AddedView {
                        device: DeviceView::of(shell, DevicesRow::Device(device.id)),
                        stays,
                    })
                    .collect()
            }),
            adding: AddingView::of(step),
            choices: (shell.adding_choices().into_iter())
                .map(|choice| ChoiceView::of(shell, choice))
                .collect(),
            player: player.map_or_else(PlayerView::default, PlayerView::of),
            answers: player.map_or_else(Vec::new, |unknown| {
                let answers = shell.player_answers(unknown).into_iter();
                answers
                    .map(|answer| AnswerView::of(answer, &unknown.same_as))
                    .collect()
            }),
            device_is_open: device.is_some(),
            adding_is_open: step.is_some(),
            player_is_open: player.is_some(),
        }
    }

    pub fn after(mut self, before: &Self) -> Self {
        if !self.device_is_open {
            self.device.clone_from(&before.device);
            self.device_rows.clone_from(&before.device_rows);
            self.added.clone_from(&before.added);
        }
        if !self.adding_is_open {
            self.adding.clone_from(&before.adding);
            self.choices.clone_from(&before.choices);
        }
        if !self.player_is_open {
            self.player.clone_from(&before.player);
            self.answers.clone_from(&before.answers);
        }
        self
    }

    pub fn rows_to_qt(&self) -> QList<QVariant> {
        maps(self.rows.iter().map(|row| {
            let player = row.player.as_ref();
            [
                ("row", QVariant::from(&row.row.repr)),
                ("device", QVariant::from(&row.device.to_qt())),
                (
                    "player",
                    QVariant::from(&player.cloned().unwrap_or_default().to_qt()),
                ),
                ("on", QVariant::from(&row.is_on)),
            ]
        }))
    }

    pub fn removed_to_qt(&self) -> QList<QVariant> {
        maps(self.removed.iter().map(|removed| {
            let mut names = QList::<QString>::default();
            for name in &removed.accepted_by {
                names.append(QString::from(name));
            }
            [
                ("name", QVariant::from(&QString::from(&removed.name))),
                ("acceptedBy", QVariant::from(&QStringList::from(&names))),
            ]
        }))
    }

    pub fn added_to_qt(&self) -> QList<QVariant> {
        maps(self.added.iter().map(|added| {
            [
                ("device", QVariant::from(&added.device.to_qt())),
                ("stays", QVariant::from(&added.stays)),
            ]
        }))
    }

    pub fn choices_to_qt(&self) -> QList<QVariant> {
        maps(self.choices.iter().map(|choice| {
            [
                ("choice", QVariant::from(&choice.choice.repr)),
                ("name", QVariant::from(&QString::from(&choice.name))),
            ]
        }))
    }

    pub fn answers_to_qt(&self) -> QList<QVariant> {
        maps(self.answers.iter().map(|answer| {
            let same = answer.same.as_ref().map(ProfileView::to_map);
            [
                ("answer", QVariant::from(&answer.answer.repr)),
                ("profile", QVariant::from(&same.unwrap_or_default())),
            ]
        }))
    }
}

impl RowView {
    fn of(shell: &Shell, row: DevicesRow) -> Self {
        Self {
            row: match row {
                DevicesRow::Player(_) => ffi::HomeRow::UnknownPlayerRow,
                DevicesRow::Device(_) => ffi::HomeRow::HomeDeviceRow,
                DevicesRow::Add => ffi::HomeRow::AddHomeDeviceRow,
                DevicesRow::Friend(_) => ffi::HomeRow::FriendConsoleRow,
                DevicesRow::Name => ffi::HomeRow::ConsoleNameRow,
                DevicesRow::ShowGames => ffi::HomeRow::ShowGamesRow,
                DevicesRow::Leave => ffi::HomeRow::LeaveHomeRow,
            },
            device: DeviceView::of(shell, row),
            player: match row {
                DevicesRow::Player(id) => shell.unknown_player(id).map(PlayerView::of),
                _ => None,
            },
            is_on: row == DevicesRow::ShowGames && shell.home_devices().shows_games,
        }
    }
}

impl DeviceView {
    /// The device of a row; for that of the name, this console.
    fn of(shell: &Shell, row: DevicesRow) -> Self {
        match row {
            DevicesRow::Device(id) | DevicesRow::Friend(id) => {
                if let Some((device, standing)) = shell.home_device(id) {
                    let adder = device
                        .depends_on
                        .first()
                        .and_then(|&adder| shell.home_device(adder));
                    return Self {
                        name: device.name.clone(),
                        seen: seen(device.seen),
                        is_server: device.kind == DeviceKind::Server,
                        is_undecided: standing == DeviceStanding::Undecided,
                        is_friend: false,
                        added_by: adder.map_or_else(String::new, |(adder, _)| adder.name.clone()),
                    };
                }
                shell.friend(id).map_or_else(Self::default, |friend| Self {
                    name: friend.name.clone(),
                    seen: seen(friend.seen),
                    is_friend: true,
                    ..Self::default()
                })
            }
            DevicesRow::Name => Self {
                name: shell.home_devices().name.clone(),
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        map([
            ("name", QVariant::from(&QString::from(&self.name))),
            ("seen", QVariant::from(&self.seen.unwrap_or(-1))),
            ("server", QVariant::from(&self.is_server)),
            ("undecided", QVariant::from(&self.is_undecided)),
            ("friend", QVariant::from(&self.is_friend)),
            ("addedBy", QVariant::from(&QString::from(&self.added_by))),
        ])
    }
}

impl AddingView {
    fn of(step: Option<&AddingStep>) -> Self {
        let mut view = Self {
            step: ffi::AddingDeviceStep::LookingForDevices,
            name: String::new(),
            is_server: false,
            digits: String::new(),
            failure: ffi::AddingDeviceFailure::DeviceDigitsDiffer,
        };
        let (shown, other) = match step {
            None | Some(AddingStep::Looking) => (ffi::AddingDeviceStep::LookingForDevices, None),
            Some(AddingStep::Meeting(name)) => {
                view.name.clone_from(name);
                (ffi::AddingDeviceStep::MeetingDevice, None)
            }
            Some(AddingStep::Compare(digits, other)) => {
                view.digits = digits.0.iter().map(u8::to_string).collect();
                (ffi::AddingDeviceStep::ComparingDigits, Some(other))
            }
            Some(AddingStep::WaitingForOther(other)) => {
                (ffi::AddingDeviceStep::WaitingForOtherDevice, Some(other))
            }
            Some(AddingStep::AskingKind(other)) => {
                (ffi::AddingDeviceStep::AskingDeviceKind, Some(other))
            }
            Some(AddingStep::Keeping(other)) => (ffi::AddingDeviceStep::KeepingDevice, Some(other)),
            Some(AddingStep::Failed(why, other)) => {
                view.failure = failure(*why);
                (ffi::AddingDeviceStep::DeviceNotAdded, other.as_ref())
            }
        };
        view.step = shown;
        if let Some(other) = other {
            view.name.clone_from(&other.name);
            view.is_server = other.kind == DeviceKind::Server;
        }
        view
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        map([
            ("step", QVariant::from(&self.step.repr)),
            ("name", QVariant::from(&QString::from(&self.name))),
            ("server", QVariant::from(&self.is_server)),
            ("digits", QVariant::from(&QString::from(&self.digits))),
            ("failure", QVariant::from(&self.failure.repr)),
        ])
    }
}

impl ChoiceView {
    fn of(shell: &Shell, choice: AddingChoice) -> Self {
        let mut name = String::new();
        let choice = match choice {
            AddingChoice::Found(id) => {
                let mut found = shell.devices_found().iter();
                if let Some(found) = found.find(|found| found.id == id) {
                    name.clone_from(&found.name);
                }
                ffi::AddingDeviceChoice::FoundDevice
            }
            AddingChoice::Address => ffi::AddingDeviceChoice::TypeDeviceAddress,
            AddingChoice::DigitsDiffer => ffi::AddingDeviceChoice::DigitsDiffer,
            AddingChoice::DigitsAreTheSame => ffi::AddingDeviceChoice::DigitsAreTheSame,
            AddingChoice::As(AddAs::Member) => ffi::AddingDeviceChoice::AddToHome,
            AddingChoice::As(AddAs::Friend) => ffi::AddingDeviceChoice::AddAsFriend,
            AddingChoice::TryAgain => ffi::AddingDeviceChoice::LookAgain,
        };
        Self { choice, name }
    }
}

impl PlayerView {
    fn of(unknown: &UnknownPlayer) -> Self {
        Self {
            profile: Some(profile(&unknown.player)),
            plays_here: unknown.plays_on == PlaysOn::ThisConsole,
            plays_on: match &unknown.plays_on {
                PlaysOn::Console(name) => name.clone(),
                PlaysOn::ThisConsole | PlaysOn::AnotherConsole => String::new(),
            },
        }
    }

    pub fn to_qt(&self) -> QMap<QMapPair_QString_QVariant> {
        let profile = self.profile.as_ref().map(ProfileView::to_map);
        map([
            ("profile", QVariant::from(&profile.unwrap_or_default())),
            ("playsHere", QVariant::from(&self.plays_here)),
            ("playsOn", QVariant::from(&QString::from(&self.plays_on))),
        ])
    }
}

impl AnswerView {
    fn of(answer: PlayerAnswer, same_as: &[Player]) -> Self {
        let mut same = None;
        let answer = match answer {
            PlayerAnswer::SameAs(id) => {
                same = same_as.iter().find(|player| player.id == id).map(profile);
                ffi::UnknownPlayerAnswer::SamePlayer
            }
            PlayerAnswer::Add => ffi::UnknownPlayerAnswer::AddPlayer,
            PlayerAnswer::KeepApart => ffi::UnknownPlayerAnswer::KeepPlayerApart,
        };
        Self { answer, same }
    }
}

/// The place of the focused row of a page, or of the stage; -1 without one.
pub fn focus(shell: &Shell, place: DevicesPlace) -> i32 {
    optional_index(match place {
        DevicesPlace::List(row) => shell.devices_rows().iter().position(|&at| at == row),
        DevicesPlace::Device(id, row) => shell.device_rows(id).iter().position(|&at| at == row),
        DevicesPlace::Removing(id, row) => {
            let added = shell.added_by(id);
            match row {
                RemovalRow::Stays(id) => added.iter().position(|(device, _)| device.id == id),
                RemovalRow::Remove => Some(added.len()),
            }
        }
        DevicesPlace::Adding(choice) => {
            (shell.adding_choices().iter()).position(|&at| Some(at) == choice)
        }
        DevicesPlace::Player(id, answer) => shell.unknown_player(id).and_then(|unknown| {
            shell
                .player_answers(unknown)
                .iter()
                .position(|&at| at == answer)
        }),
    })
}

fn profile(player: &Player) -> ProfileView {
    ProfileView::named(&player.name, &player.avatar)
}

fn seen(seen: Seen) -> Option<i64> {
    match seen {
        Seen::Now => Some(0),
        Seen::At(time) => Some(unix_ms(time)),
        Seen::Never => None,
    }
}

fn action(row: DeviceRow) -> ffi::HomeDeviceAction {
    match row {
        DeviceRow::Name => ffi::HomeDeviceAction::NameHomeDevice,
        DeviceRow::Keep => ffi::HomeDeviceAction::KeepHomeDevice,
        DeviceRow::Remove => ffi::HomeDeviceAction::RemoveHomeDevice,
    }
}

fn failure(why: NotAdded) -> ffi::AddingDeviceFailure {
    match why {
        NotAdded::DigitsDiffer => ffi::AddingDeviceFailure::DeviceDigitsDiffer,
        NotAdded::Refused => ffi::AddingDeviceFailure::DeviceRefused,
        NotAdded::SameConsole => ffi::AddingDeviceFailure::DeviceIsThisConsole,
        NotAdded::Lost => ffi::AddingDeviceFailure::DeviceLost,
        NotAdded::NotFound => ffi::AddingDeviceFailure::NoDeviceThere,
        NotAdded::InAnotherHome => ffi::AddingDeviceFailure::DeviceInAnotherHome,
        NotAdded::Failed => ffi::AddingDeviceFailure::DeviceNotKept,
    }
}
