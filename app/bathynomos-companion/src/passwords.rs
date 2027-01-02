//! The keys of the repositories, which the system keeps with the passwords of the player.
//!
//! The system may ask the player first, so that no call belongs in the thread of the window.

use keyring::{Entry, Error, Result};

const SERVICE: &str = "BathynomOS";

pub fn keep(address: &str, key: &str) -> Result<()> {
    Entry::new(SERVICE, address)?.set_password(key)
}

pub fn get(address: &str) -> Result<String> {
    Entry::new(SERVICE, address)?.get_password()
}

pub fn forget(address: &str) -> Result<()> {
    match Entry::new(SERVICE, address)?.delete_credential() {
        Err(Error::NoEntry) => Ok(()),
        forgotten => forgotten,
    }
}

// A machine that tests Linux programs has no service of passwords.
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn the_system_keeps_a_key_until_it_is_forgotten() -> Result<()> {
        let address = format!("example.org/test-{}", std::process::id());
        keep(&address, "a key")?;
        assert_eq!(get(&address)?, "a key");
        forget(&address)?;
        assert!(matches!(get(&address), Err(Error::NoEntry)));
        forget(&address)
    }
}
