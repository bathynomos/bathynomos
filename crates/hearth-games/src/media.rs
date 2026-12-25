//! `org.hearth.Media1`, served beside `org.hearth.Game1` for an app that can go on behind
//! another program.

use std::os::fd::OwnedFd;

use futures_util::StreamExt;
use futures_util::stream::{BoxStream, SelectAll};
use zbus::proxy::CacheProperties;
use zbus::{Connection, proxy};

use crate::games::{Game, Result};

/// What the names of the interface's own errors start with.
const ERRORS: &str = "org.hearth.Media1.Error.";

#[proxy(
    interface = "org.hearth.Media1",
    default_service = "org.hearth.Media1",
    default_path = "/org/hearth/Media1"
)]
trait Media1 {
    fn play(&self) -> zbus::Result<()>;

    fn pause(&self) -> zbus::Result<()>;

    fn next(&self) -> zbus::Result<()>;

    fn previous(&self) -> zbus::Result<()>;

    fn open_cover(&self) -> zbus::Result<zbus::OwnedFd>;

    #[zbus(property)]
    fn in_front(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn set_in_front(&self, value: bool) -> zbus::Result<()>;

    #[zbus(property)]
    fn controllable(&self) -> zbus::Result<bool>;

    /// `playing`, `paused` or `stopped`.
    #[zbus(property)]
    fn state(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn title(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn artist(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn cover_revision(&self) -> zbus::Result<u32>;
}

/// What an app does with its music, as it says itself.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub enum MediaState {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl MediaState {
    /// Reads the `State` property. A value this library does not know is not music that
    /// plays.
    fn from_property(value: &str) -> Self {
        match value {
            "playing" => Self::Playing,
            "paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// What an app says of its music. The texts are the app's, in one line of 200 characters at
/// most, without control or bidirectional characters.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct MediaStatus {
    /// Whether the app takes a [`MediaOrder`], and can go on behind another program.
    pub controllable: bool,
    pub state: MediaState,
    pub title: String,
    pub artist: String,
    /// 0 without a cover, and another value at each new one.
    pub cover_revision: u32,
}

/// What the player asks an app to do with its music.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MediaOrder {
    Play,
    Pause,
    Next,
    Previous,
}

/// The connections to the interface of one app.
#[derive(Clone, Debug)]
pub(crate) struct MediaProxies {
    /// Cached, for the events: also while the app is frozen.
    watch: Media1Proxy<'static>,
    /// Uncached.
    control: Media1Proxy<'static>,
}

impl MediaProxies {
    pub(crate) async fn new(connection: &Connection) -> zbus::Result<Self> {
        let proxy = |cache| {
            Media1Proxy::builder(connection)
                .cache_properties(cache)
                .build()
        };
        Ok(Self {
            watch: proxy(CacheProperties::Yes).await?,
            control: proxy(CacheProperties::No).await?,
        })
    }

    pub(crate) async fn status(&self) -> zbus::Result<MediaStatus> {
        let watch = &self.watch;
        Ok(MediaStatus {
            controllable: watch.controllable().await?,
            state: MediaState::from_property(&watch.state().await?),
            title: watch.title().await?,
            artist: watch.artist().await?,
            cover_revision: watch.cover_revision().await?,
        })
    }

    /// An item at the start, then at each change of what [`MediaProxies::status`] reads; one
    /// change can give several.
    pub(crate) async fn changes(&self) -> SelectAll<BoxStream<'static, ()>> {
        let watch = &self.watch;
        let mut changes = SelectAll::new();
        changes.push(watch.receive_controllable_changed().await.map(drop).boxed());
        changes.push(watch.receive_state_changed().await.map(drop).boxed());
        changes.push(watch.receive_title_changed().await.map(drop).boxed());
        changes.push(watch.receive_artist_changed().await.map(drop).boxed());
        changes.push(
            watch
                .receive_cover_revision_changed()
                .await
                .map(drop)
                .boxed(),
        );
        changes
    }
}

/// The music of an open app that can go on behind another program. Its requests thaw a
/// frozen app for as long as they take; one that has to obey is resumed first
/// ([`Game::resume`]). Each fails with [`Error::Ended`](crate::Error::Ended) if the app ended
/// instead.
#[derive(Clone, Debug)]
pub struct Media {
    game: Game,
    proxies: MediaProxies,
}

impl Media {
    pub(crate) fn new(game: Game, proxies: MediaProxies) -> Self {
        Self { game, proxies }
    }

    /// What the app last said; [`Game::events`] tells the changes.
    pub async fn status(&self) -> Result<MediaStatus> {
        Ok(self.proxies.status().await?)
    }

    /// Whether the app was last told that its window is on the screen, which a shell that
    /// starts again does not know.
    pub async fn is_in_front(&self) -> Result<bool> {
        Ok(self.proxies.watch.in_front().await?)
    }

    /// Tells the app whether its window is on the screen, and bounds its memory more tightly
    /// while it is not. Returns whether it is so. An app that takes no orders, or still holds
    /// a controller after a second, does not go behind: it is to be paused, and takes itself
    /// to be in front once resumed.
    pub async fn set_in_front(&self, in_front: bool) -> Result<bool> {
        let control = &self.proxies.control;
        let write = async { taken(control.set_in_front(in_front).await) };
        if in_front {
            self.game.bound_memory(false).await;
        }
        let done = self
            .game
            .asked("Setting InFront", write)
            .await?
            .unwrap_or(false);
        if done && !in_front {
            self.game.bound_memory(true).await;
        }
        Ok(done)
    }

    /// Passes `order` on to the app, and returns whether it was told.
    pub async fn order(&self, order: MediaOrder) -> Result<bool> {
        let control = &self.proxies.control;
        let call = async {
            taken(match order {
                MediaOrder::Play => control.play().await,
                MediaOrder::Pause => control.pause().await,
                MediaOrder::Next => control.next().await,
                MediaOrder::Previous => control.previous().await,
            })
        };
        let told = self.game.asked("The order", call).await?;
        Ok(told.unwrap_or(false))
    }

    /// Opens the picture of what plays, for reading: a regular file, which the app chose and
    /// can change. `None` when there is none that can be read.
    pub async fn cover(&self) -> Result<Option<OwnedFd>> {
        let control = &self.proxies.control;
        let call = async {
            match control.open_cover().await {
                Ok(cover) => Ok(Some(cover.into())),
                Err(error) if is_refusal(&error) => Ok(None),
                Err(error) => Err(error),
            }
        };
        Ok(self.game.asked("OpenCover", call).await?.flatten())
    }
}

/// Whether the engine did what it was asked, or refused.
fn taken(answer: zbus::Result<()>) -> zbus::Result<bool> {
    match answer {
        Ok(()) => Ok(true),
        Err(error) if is_refusal(&error) => {
            tracing::info!("the app did not do what it was asked: {error}");
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Whether `error` is one of the interface's own.
fn is_refusal(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::MethodError(name, _, _) if name.starts_with(ERRORS))
}
