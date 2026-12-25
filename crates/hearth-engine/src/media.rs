//! `org.hearth.Media1`, beside `org.hearth.Game1` on the control socket of an app that can go
//! on behind another program.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use calloop::channel::Sender;
use futures_channel::{mpsc as queue, oneshot};
use zbus::object_server::Interface;
use zbus::{Connection, DBusError, OwnedFd, Variant, fdo, interface};

use crate::control::{Event, Shared, announced};

/// Object path of the media interface.
pub(crate) const PATH: &str = "/org/hearth/Media1";

/// What the app does, as it last said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaState {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl MediaState {
    pub fn parse(value: &str) -> Option<MediaState> {
        match value {
            "playing" => Some(MediaState::Playing),
            "paused" => Some(MediaState::Paused),
            "stopped" => Some(MediaState::Stopped),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            MediaState::Playing => "playing",
            MediaState::Paused => "paused",
            MediaState::Stopped => "stopped",
        }
    }
}

/// What the app says of what it plays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playback {
    /// Whether it takes orders.
    pub controllable: bool,
    pub state: MediaState,
    pub title: String,
    pub artist: String,
    /// 0 without a cover.
    pub cover_revision: u32,
}

/// What the engine reports to its clients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaStatus {
    pub playback: Playback,
    /// Whether the window of the app is on the screen.
    pub in_front: bool,
}

impl Default for MediaStatus {
    fn default() -> MediaStatus {
        MediaStatus {
            playback: Playback::default(),
            in_front: true,
        }
    }
}

/// What the player asked the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaOrder {
    Play,
    Pause,
    Next,
    Previous,
}

/// Why the engine did not obey.
#[derive(Debug, DBusError)]
#[zbus(prefix = "org.hearth.Media1.Error")]
pub enum MediaError {
    #[zbus(error)]
    Bus(zbus::Error),
    /// The app still holds a controller.
    HoldsControllers(String),
    /// The app takes no orders.
    NotControllable(String),
    /// There is no cover, or its file cannot be read.
    NoCover(String),
}

/// A method call or property write waiting for the main thread. One that is dropped without
/// an answer, because the engine is exiting, is never answered, as a control request is.
#[derive(Debug)]
pub enum MediaRequest {
    /// A write of `InFront`.
    InFront(bool, MediaReply<()>),
    Order(MediaOrder, MediaReply<()>),
    /// `OpenCover()`.
    OpenCover(MediaReply<std::os::fd::OwnedFd>),
}

/// The answer that a client waits for.
#[derive(Debug)]
pub struct MediaReply<T>(oneshot::Sender<Result<T, MediaError>>);

impl<T> MediaReply<T> {
    pub fn send(self, answer: Result<T, MediaError>) {
        // The client may have disconnected meanwhile.
        let _ = self.0.send(answer);
    }
}

/// The interface instance of one connection.
pub(crate) struct Media {
    pub(crate) shared: Arc<Shared>,
    pub(crate) requests: Sender<MediaRequest>,
    /// The queue of this connection's announcer.
    pub(crate) queue: queue::UnboundedSender<Event>,
}

impl Media {
    async fn forward<T>(
        &self,
        request: impl FnOnce(MediaReply<T>) -> MediaRequest,
    ) -> Result<T, MediaError> {
        let (done, answer) = oneshot::channel();
        // A request that cannot be sent is dropped with its reply.
        let _ = self.requests.send(request(MediaReply(done)));
        let Ok(answer) = answer.await else {
            tracing::info!("the engine is exiting; the call ends with it");
            return std::future::pending().await;
        };
        announced(&self.queue).await;
        answer
    }

    async fn order(&self, order: MediaOrder) -> Result<(), MediaError> {
        self.forward(|reply| MediaRequest::Order(order, reply))
            .await
    }

    fn playback(&self) -> Playback {
        self.shared.media().playback
    }
}

/// Announces what is new in `media` for a client that knows `known`, all at once: a title
/// comes with its artist.
pub(crate) async fn emit(
    connection: &Connection,
    known: &MediaStatus,
    media: &MediaStatus,
) -> zbus::Result<()> {
    let (old, new) = (&known.playback, &media.playback);
    let mut changed: HashMap<&str, Variant<'_>> = HashMap::new();
    if old.controllable != new.controllable {
        changed.insert("Controllable", new.controllable.into());
    }
    if old.state != new.state {
        changed.insert("State", new.state.as_str().into());
    }
    if old.title != new.title {
        changed.insert("Title", new.title.as_str().into());
    }
    if old.artist != new.artist {
        changed.insert("Artist", new.artist.as_str().into());
    }
    if old.cover_revision != new.cover_revision {
        changed.insert("CoverRevision", new.cover_revision.into());
    }
    if known.in_front != media.in_front {
        changed.insert("InFront", media.in_front.into());
    }
    if changed.is_empty() {
        return Ok(());
    }
    let iface = connection
        .object_server()
        .interface::<_, Media>(PATH)
        .await?;
    fdo::Properties::properties_changed(
        iface.signal_emitter(),
        Media::name(),
        changed,
        Cow::Borrowed(&[]),
    )
    .await
}

#[interface(name = "org.hearth.Media1")]
impl Media {
    async fn play(&self) -> Result<(), MediaError> {
        self.order(MediaOrder::Play).await
    }

    async fn pause(&self) -> Result<(), MediaError> {
        self.order(MediaOrder::Pause).await
    }

    async fn next(&self) -> Result<(), MediaError> {
        self.order(MediaOrder::Next).await
    }

    async fn previous(&self) -> Result<(), MediaError> {
        self.order(MediaOrder::Previous).await
    }

    async fn open_cover(&self) -> Result<OwnedFd, MediaError> {
        let cover = self.forward(MediaRequest::OpenCover).await?;
        Ok(cover.into())
    }

    #[zbus(property(emits_changed_signal = "false"))]
    async fn in_front(&self) -> bool {
        self.shared.media().in_front
    }

    #[zbus(property)]
    async fn set_in_front(&self, value: bool) -> Result<(), MediaError> {
        self.forward(|reply| MediaRequest::InFront(value, reply))
            .await
    }

    #[zbus(property)]
    async fn controllable(&self) -> bool {
        self.playback().controllable
    }

    #[zbus(property)]
    async fn state(&self) -> String {
        self.playback().state.as_str().to_owned()
    }

    #[zbus(property)]
    async fn title(&self) -> String {
        self.playback().title
    }

    #[zbus(property)]
    async fn artist(&self) -> String {
        self.playback().artist
    }

    #[zbus(property)]
    async fn cover_revision(&self) -> u32 {
        self.playback().cover_revision
    }
}
