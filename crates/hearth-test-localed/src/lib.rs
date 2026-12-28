//! A fake systemd-localed, for the shell's tests and `cargo xtask
//! shell-screens`. Test support only: no product binary depends on it.
//!
//! It serves the `Locale` property of `org.freedesktop.locale1`, empty at
//! first as on a new console, and announces its changes.

use async_io::block_on;
use zbus::connection::{Builder, Connection};
use zbus::fdo;
use zbus::object_server::SignalEmitter;

const BUS_NAME: &str = "org.freedesktop.locale1";
const PATH: &str = "/org/freedesktop/locale1";

struct Localed {
    locale: Vec<String>,
}

#[zbus::interface(name = "org.freedesktop.locale1")]
impl Localed {
    #[zbus(property)]
    fn locale(&self) -> Vec<String> {
        self.locale.clone()
    }

    async fn set_locale(
        &mut self,
        locale: Vec<String>,
        _interactive: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.locale = locale;
        self.locale_changed(&emitter).await?;
        Ok(())
    }
}

/// localed on a private bus, gone when dropped.
pub struct FakeLocaled {
    connection: Connection,
}

impl FakeLocaled {
    /// Serves the bus at `address`.
    pub fn start(address: &str) -> zbus::Result<Self> {
        let localed = Localed { locale: Vec::new() };
        let connection = Builder::address(address)
            .serve_at(PATH, localed)
            .name(BUS_NAME)
            .build();
        let connection = block_on(connection)?;
        Ok(Self { connection })
    }

    /// Changes `LANG`, as another client than the shell does.
    pub fn set_locale(&self, lang: &str) -> zbus::Result<()> {
        block_on(async {
            let server = self.connection.object_server();
            let localed = server.interface::<_, Localed>(PATH).await?;
            localed.get_mut().await.locale = vec![format!("LANG={lang}")];
            localed
                .get()
                .await
                .locale_changed(localed.signal_emitter())
                .await
        })
    }
}
