//! What an app moves between the saves of the games of `tests/roms/hearth-test`: a token, which
//! one of the two games has. Each move counts in both saves, so that two saves which do not come
//! from the same exchange differ in that number even when one of them has the token.

/// The token that goes from one game to the other.
pub const TOKEN: &str = "moved by an app";
/// The token of a game that no app is given.
pub const KEPT_TOKEN: &str = "not for any app";

const SIGNATURE: &[u8] = b"HRTH";
const TOKEN_LENGTH: usize = 16;
const LENGTH: usize = TOKEN_LENGTH + 4;

/// Where the save memory has the pocket, then what the game found there when it last started.
const HELD: usize = 16;
const FOUND: usize = HELD + LENGTH;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pocket {
    /// Empty when the game has no token.
    pub token: String,
    pub moves: u32,
}

impl Pocket {
    /// The pocket in the save memory `ram`; `None` if that is not the save of the test game.
    pub fn held(ram: &[u8]) -> Option<Self> {
        Self::at(ram, HELD)
    }

    /// The pocket as the game found it when it last started.
    pub fn found(ram: &[u8]) -> Option<Self> {
        Self::at(ram, FOUND)
    }

    fn at(ram: &[u8], start: usize) -> Option<Self> {
        if !ram.starts_with(SIGNATURE) {
            return None;
        }
        let (token, moves) = ram.get(start..start + LENGTH)?.split_at(TOKEN_LENGTH);
        let end = token.iter().position(|&byte| byte == 0)?;
        Some(Self {
            token: str::from_utf8(&token[..end]).ok()?.to_owned(),
            moves: u32::from_le_bytes(moves.try_into().ok()?),
        })
    }

    /// Puts the pocket in the save memory `ram`; `None` if it has no room for it.
    pub fn put(&self, ram: &mut [u8]) -> Option<()> {
        let (token, moves) = ram.get_mut(HELD..HELD + LENGTH)?.split_at_mut(TOKEN_LENGTH);
        token.fill(0);
        token[..TOKEN_LENGTH - 1]
            .get_mut(..self.token.len())?
            .copy_from_slice(self.token.as_bytes());
        moves.copy_from_slice(&self.moves.to_le_bytes());
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pocket_is_where_the_game_has_it() {
        let mut ram = vec![0; 64];
        assert_eq!(Pocket::held(&ram), None, "it is not a save of the game");
        ram[..4].copy_from_slice(SIGNATURE);
        let pocket = Pocket {
            token: TOKEN.to_owned(),
            moves: 3,
        };
        assert_eq!(pocket.put(&mut ram), Some(()));
        assert_eq!(&ram[16..36], b"moved by an app\0\x03\0\0\0");
        assert_eq!(Pocket::held(&ram), Some(pocket));
        let nothing = Pocket {
            token: String::new(),
            moves: 0,
        };
        assert_eq!(Pocket::found(&ram), Some(nothing));
    }

    #[test]
    fn a_token_that_does_not_fit_is_refused() {
        let pocket = Pocket {
            token: "a token too long".to_owned(),
            moves: 0,
        };
        assert_eq!(pocket.put(&mut [0; 64]), None);
        assert_eq!(pocket.put(&mut [0; 20]), None);
    }
}
