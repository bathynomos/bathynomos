//! The names that a game has for itself, one for each language that its maker chose.

use crate::title;

/// None is empty, and each is fit to be shown.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct OwnNames(Vec<(&'static str, String)>);

impl OwnNames {
    /// Each with its language, such as `fr` or `zh-CN`.
    pub(crate) fn new(names: impl IntoIterator<Item = (&'static str, String)>) -> Self {
        let names = names
            .into_iter()
            .map(|(language, name)| (language, title::sanitize(&name)));
        Self(names.filter(|(_, name)| !name.is_empty()).collect())
    }

    /// The name for who speaks `language`, such as `fr` or `pt-BR`: that in English when the game
    /// has none for them, or else its first one.
    pub fn spoken(&self, language: &str) -> Option<&str> {
        let base = language.split('-').next();
        let same = |own: &str| own == language || Some(own) == base;
        let names = self.0.iter();
        let name = names.clone().find(|(own, _)| same(own));
        let name = name.or_else(|| names.clone().find(|(own, _)| *own == "en"));
        name.or(self.0.first()).map(|(_, name)| name.as_str())
    }
}

/// The text before the first zero, in UTF-16 with the least byte first.
pub(crate) fn text(bytes: &[u8]) -> String {
    let units = bytes.as_chunks::<2>().0.iter();
    let units: Vec<_> = units
        .map(|unit| u16::from_le_bytes(*unit))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_named_in_the_language_of_the_player() {
        let names = |names: &[(&'static str, &str)]| {
            OwnNames::new(names.iter().map(|(own, name)| (*own, (*name).to_owned())))
        };
        let all = names(&[
            ("ja", "探求"),
            ("en", "Quest"),
            ("fr", "Quête"),
            ("de", " "),
        ]);
        assert_eq!(all.spoken("fr"), Some("Quête"));
        assert_eq!(all.spoken("de"), Some("Quest"));
        assert_eq!(all.spoken("sv"), Some("Quest"));
        assert_eq!(names(&[("ja", "探求")]).spoken("fr"), Some("探求"));
        assert_eq!(names(&[]).spoken("fr"), None);

        let all = names(&[("pt", "Busca"), ("zh-CN", "探索"), ("zh-TW", "探險")]);
        assert_eq!(all.spoken("pt-BR"), Some("Busca"));
        assert_eq!(all.spoken("zh-TW"), Some("探險"));
    }
}
