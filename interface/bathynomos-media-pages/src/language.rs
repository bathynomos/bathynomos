//! The language that the pages speak.

#![allow(unsafe_code)]

use bathynomos_film_core::language::Names;

#[cxx::bridge(namespace = "bathynomos::media")]
mod ffi {
    // SAFETY: declared with the header that defines them; the last one gives the
    // application a translator, whose data lasts as long as the program.
    unsafe extern "C++" {
        include!("bathynomos-media-pages/language.h");

        fn languages() -> Vec<String>;
        #[rust_name = "written_language"]
        fn writtenLanguage(locale: &str) -> String;
        #[rust_name = "install_translation"]
        fn installTranslation(translation: &'static [u8]);
    }
}

// `TRANSLATIONS`, every translation of the pages by its locale, and `SOURCE`, the place
// there of the source text's.
include!(concat!(env!("OUT_DIR"), "/translations.rs"));

// `NAMES`, those of all the languages in each of those of the pages.
include!(concat!(env!("OUT_DIR"), "/names.rs"));

/// The names of the languages in that of this locale, such as `fr_FR`.
pub fn names(locale: &str) -> Names {
    let spoken = locale.split('_').next().unwrap_or(locale);
    let find = |wanted| NAMES.iter().find(|(locale, _)| *locale == wanted);
    let names = find(locale).or_else(|| find(spoken));
    Names::read(locale, names.map_or(b"{\"main\":{}}", |(_, names)| names))
}

/// Which of the languages `offered` is the first of those `preferred`, whatever the
/// country: one written in the same script, if a language has several.
fn choose(preferred: &[String], offered: &[&str]) -> Option<usize> {
    let written = offered.iter().map(|locale| ffi::written_language(locale));
    let written: Vec<_> = written.collect();
    preferred.iter().find_map(|locale| {
        let wanted = ffi::written_language(locale);
        written.iter().position(|language| *language == wanted)
    })
}

/// Has the pages speak the language of the system, and tells its locale. Called once Qt
/// has started, before the window, by a program that has no other language to choose.
pub fn speak() -> &'static str {
    let offered: Vec<_> = TRANSLATIONS.iter().map(|(locale, _)| *locale).collect();
    let chosen = choose(&ffi::languages(), &offered).unwrap_or(SOURCE);
    let (locale, translation) = TRANSLATIONS[chosen];
    ffi::install_translation(translation);
    locale
}

#[cfg(test)]
mod tests {
    use bathynomos_film_core::language::Language;

    use super::*;

    #[test]
    fn the_languages_have_names_in_each_of_those_of_the_pages() {
        let french = Language::read("fr");
        for (locale, _) in TRANSLATIONS {
            let name = french.as_ref().map(|french| names(locale).name(french));
            assert!(name.is_some_and(|name| name != "fr"), "{locale}");
        }
    }

    #[test]
    fn the_first_language_offered_is_chosen_whatever_its_country() {
        const OFFERED: [&str; 5] = ["en_GB", "fr_FR", "pt_BR", "zh_CN", "zh_TW"];
        for (preferred, chosen) in [
            (&["fr-CA", "en-US"][..], Some("fr_FR")),
            (&["tlh", "fr"], Some("fr_FR")),
            (&["tlh"], None),
            (&[], None),
            (&["pt-PT"], Some("pt_BR")),
            (&["zh-Hans-HK"], Some("zh_CN")),
            (&["zh-HK"], Some("zh_TW")),
        ] {
            let tags: Vec<_> = preferred.iter().map(ToString::to_string).collect();
            let found = choose(&tags, &OFFERED).map(|place| OFFERED[place]);
            assert_eq!(found, chosen, "{preferred:?}");
        }
    }
}
