//! What the computer has to be told of the controllers of the players.

use std::iter;

use hearth_engine_io::input::layout::id;
use hearth_engine_io::input::{Pad, Player, Stick};

use crate::link::Command;
use crate::source::{CONTROLLERS, Controller, ControllerState, Family, button};

const BUTTONS: [(u16, u32); 14] = [
    (id::B, button::SOUTH),
    (id::A, button::EAST),
    (id::Y, button::WEST),
    (id::X, button::NORTH),
    (id::SELECT, button::SELECT),
    (id::START, button::START),
    (id::UP, button::UP),
    (id::DOWN, button::DOWN),
    (id::LEFT, button::LEFT),
    (id::RIGHT, button::RIGHT),
    (id::L, button::LEFT_SHOULDER),
    (id::R, button::RIGHT_SHOULDER),
    (id::L3, button::LEFT_STICK),
    (id::R3, button::RIGHT_STICK),
];

/// The gamepads that the computer knows, in the order of the players.
#[derive(Default)]
pub struct Controllers([Option<Known>; CONTROLLERS as usize]);

#[derive(Clone, Copy)]
struct Known {
    /// That of [`Player`].
    gamepad: u64,
    state: ControllerState,
}

impl Controllers {
    /// What to tell so that the computer knows the gamepads as they are now.
    pub fn follow<'a>(&mut self, player: impl Fn(usize) -> Option<Player<'a>>) -> Vec<Command> {
        let mut commands = Vec::new();
        for ((port, number), known) in iter::zip(0.., 0..).zip(&mut self.0) {
            let Some(player) = player(port) else {
                if known.take().is_some() {
                    commands.push(Command::Disconnect(number));
                }
                continue;
            };
            let now = Known {
                gamepad: player.id,
                state: state(player.pad),
            };
            let before = known
                .replace(now)
                .filter(|known| known.gamepad == player.id);
            if before.is_none() {
                let controller = Controller::new(family(player.vendor), player.vibrates);
                commands.push(Command::Connect(number, controller));
            }
            if before.map(|known| known.state).unwrap_or_default() != now.state {
                commands.push(Command::Send(number, now.state));
            }
        }
        commands
    }
}

fn state(pad: &Pad) -> ControllerState {
    let is_held = |id: u16| pad.buttons & (1 << id) != 0;
    // A trigger that is only a button says no more than that it is pulled.
    let trigger = |pulled: u8, id| match pulled {
        0 if is_held(id) => u8::MAX,
        pulled => pulled,
    };
    // Down is positive on a pad.
    let stick = |stick: Stick| (stick.x, stick.y.saturating_neg());
    ControllerState {
        buttons: BUTTONS
            .iter()
            .filter(|&&(id, _)| is_held(id))
            .fold(0, |buttons, (_, button)| buttons | button),
        left_trigger: trigger(pad.triggers[0], id::L2),
        right_trigger: trigger(pad.triggers[1], id::R2),
        left_stick: stick(pad.left),
        right_stick: stick(pad.right),
    }
}

/// The family of a controller, by its maker.
fn family(vendor: u16) -> Family {
    match vendor {
        0x045e => Family::Xbox,
        0x054c => Family::PlayStation,
        0x057e => Family::Nintendo,
        _ => Family::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(controllers: &mut Controllers, players: &[Option<(u64, Pad)>]) -> Vec<String> {
        let commands = controllers.follow(|port| {
            let (id, pad) = players.get(port)?.as_ref()?;
            Some(Player {
                id: *id,
                vendor: 0x054c,
                vibrates: true,
                pad,
            })
        });
        commands
            .iter()
            .map(|command| match command {
                Command::Connect(number, _) => format!("{number} comes"),
                Command::Send(number, state) => format!("{number} holds {:#x}", state.buttons),
                Command::Disconnect(number) => format!("{number} leaves"),
                _ => "something else".to_owned(),
            })
            .collect()
    }

    #[test]
    fn the_computer_is_told_of_what_changes_alone() {
        let mut controllers = Controllers::default();
        let idle = Pad::NEUTRAL;
        let south = Pad {
            buttons: 1 << id::B,
            ..idle
        };
        let first = [Some((1, south)), Some((2, idle))];
        let expected = ["0 comes", "0 holds 0x1000", "1 comes"];
        assert_eq!(told(&mut controllers, &first), expected);
        assert!(told(&mut controllers, &first).is_empty());
        let released = [Some((1, idle)), Some((2, idle))];
        assert_eq!(told(&mut controllers, &released), ["0 holds 0x0"]);
        assert_eq!(told(&mut controllers, &[None, released[1]]), ["0 leaves"]);
        let replaced = [Some((3, idle)), Some((4, idle))];
        assert_eq!(told(&mut controllers, &replaced), ["0 comes", "1 comes"]);
    }

    #[test]
    fn a_pad_is_told_as_the_computer_reads_it() {
        let pad = Pad {
            buttons: 1 << id::X | 1 << id::L2 | 1 << id::R2 | 1 << id::R3,
            triggers: [90, 0],
            left: Stick { x: 5, y: i16::MIN },
            ..Pad::NEUTRAL
        };
        let expected = ControllerState {
            buttons: button::NORTH | button::RIGHT_STICK,
            left_trigger: 90,
            right_trigger: 255,
            left_stick: (5, i16::MAX),
            right_stick: (0, 0),
        };
        assert_eq!(state(&pad), expected);
    }
}
