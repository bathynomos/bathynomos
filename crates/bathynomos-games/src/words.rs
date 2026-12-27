//! A program's own words for the values of a setting of the console, as the `[settings.<name>]`
//! table of a recipe or of a player engine gives them.

use std::collections::BTreeMap;

/// The word for any value that a table does not list.
const OTHER: &str = "other";

/// The program's words for the values of a setting.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Words {
    by_value: BTreeMap<String, String>,
    other: String,
}

/// Why a table of words is refused, in words that follow its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum WordsError {
    #[error("lacks {OTHER}, for any other value")]
    NoOther,
    #[error("has a null character")]
    NullCharacter,
}

impl Words {
    /// The program's word for `value`.
    pub fn word(&self, value: &str) -> &str {
        self.by_value.get(value).unwrap_or(&self.other)
    }
}

impl TryFrom<BTreeMap<String, String>> for Words {
    type Error = WordsError;

    fn try_from(mut by_value: BTreeMap<String, String>) -> Result<Self, WordsError> {
        if by_value.values().any(|word| word.contains('\0')) {
            return Err(WordsError::NullCharacter);
        }
        let other = by_value.remove(OTHER).ok_or(WordsError::NoOther)?;
        Ok(Self { by_value, other })
    }
}
