//! What ICU knows of a language of the interface (`cpp/language.h`).

pub use ffi::{language_name, twelve_hour_clock};

#[cxx::bridge(namespace = "bathynomos")]
mod ffi {
    // SAFETY: the declarations match cpp/language.h.
    unsafe extern "C++" {
        include!("bathynomos-shell/language.h");

        #[rust_name = "language_name"]
        fn languageName(locale: &str) -> Result<String>;
        #[rust_name = "twelve_hour_clock"]
        fn twelveHourClock(locale: &str) -> Result<bool>;
    }
}
