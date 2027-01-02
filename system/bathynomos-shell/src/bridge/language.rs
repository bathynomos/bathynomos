//! What ICU knows of a language of the interface (`cpp/language.h`).

pub use ffi::{language_name, sort_key, twelve_hour_clock, year_first};

#[cxx::bridge(namespace = "bathynomos")]
mod ffi {
    // SAFETY: the declarations match cpp/language.h.
    unsafe extern "C++" {
        include!("bathynomos-shell/language.h");

        #[rust_name = "language_name"]
        fn languageName(locale: &str, with_script: bool) -> Result<String>;
        #[rust_name = "sort_key"]
        fn sortKey(text: &str) -> Result<Vec<u8>>;
        #[rust_name = "twelve_hour_clock"]
        fn twelveHourClock(locale: &str) -> Result<bool>;
        #[rust_name = "year_first"]
        fn yearFirst(locale: &str) -> Result<bool>;
    }
}
