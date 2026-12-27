//! The players of a console whose games see which controllers are connected.

use std::ffi::c_uint;

use crate::libretro::Controller;

/// The most controllers that such a console has.
const PLAYERS: usize = 4;

/// Connects a controller to the console for each player who comes. The first player is always
/// there, and none leaves: a controller that is away comes back to its player.
pub struct Joining {
    /// The libretro device of every player.
    device: c_uint,
    joined: [bool; PLAYERS],
}

impl Joining {
    pub fn new(device: c_uint) -> Joining {
        Joining {
            device,
            joined: [false; PLAYERS],
        }
    }

    /// The controllers of those who came since the last call; `has_controller` tells which
    /// players have one, 0 for the first.
    pub fn arrivals(&mut self, has_controller: impl Fn(usize) -> bool) -> Vec<Controller> {
        let mut arrivals = Vec::new();
        for ((port, player), joined) in (0..).zip(0..).zip(&mut self.joined) {
            if !*joined && (player == 0 || has_controller(player)) {
                *joined = true;
                arrivals.push(Controller::at(port, self.device));
            }
        }
        arrivals
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_join_once_each() {
        let mut joining = Joining::new(1);
        assert_eq!(joining.arrivals(|_| false), [Controller::at(0, 1)]);
        let third = |player| player == 0 || player == 2;
        assert_eq!(joining.arrivals(third), [Controller::at(2, 1)]);
        assert_eq!(joining.arrivals(|_| false), []);
        assert_eq!(joining.arrivals(third), []);
        assert_eq!(
            joining.arrivals(|_| true),
            [Controller::at(1, 1), Controller::at(3, 1)]
        );
    }
}
