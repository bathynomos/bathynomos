//! What an app is told while it runs, and what it asks, over the Unix socket
//! that `HEARTH_APP` names (`protocols/recipe.md`).

use std::fs;
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::str;

use anyhow::Context as _;
use hearth_engine::ControllerHints;
use hearth_engine::media::{MediaOrder, MediaState, Playback};
use hearth_recipe::cleaned;

/// Where the app finds the socket.
pub const SOCKET: &str = "/run/hearth/app.sock";

/// The longest line an app may send, its end included: the longest path fits.
const LINE_LIMIT: usize = 4096 + 64;

/// The one connection of the app, if there is one.
#[derive(Debug)]
pub struct Link {
    hints: ControllerHints,
    /// Whether the app can go on behind another program.
    background: bool,
    /// Whether it does.
    behind: bool,
    /// The covers it has given since it started.
    covers: u32,
    connection: Option<Connection>,
}

#[derive(Debug)]
struct Connection {
    stream: Rc<UnixStream>,
    /// What came after the last whole line.
    rest: Vec<u8>,
    /// The app wants to know before it is paused.
    asked: bool,
    /// The pauses it was told of and has not answered.
    unanswered: u32,
    playback: Playback,
    cover: Option<PathBuf>,
}

/// What the app said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Nothing,
    /// It is ready for the last pause it was told of.
    Ready,
    /// This connection is closed.
    Gone,
}

impl Link {
    pub fn listen(
        hints: ControllerHints,
        background: bool,
    ) -> anyhow::Result<(Link, UnixListener)> {
        let listen = || {
            fs::create_dir_all("/run/hearth")?;
            let listener = UnixListener::bind(SOCKET)?;
            listener.set_nonblocking(true)?;
            std::io::Result::Ok(listener)
        };
        let listener = listen().with_context(|| format!("cannot listen on {SOCKET}"))?;
        let link = Link {
            hints,
            background,
            behind: false,
            covers: 0,
            connection: None,
        };
        Ok((link, listener))
    }

    /// Takes the connection that waits, in place of the one before, and tells
    /// it the values in force.
    pub fn accept(&mut self, listener: &UnixListener) -> Option<Rc<UnixStream>> {
        let (stream, _) = listener.accept().ok()?;
        stream.set_nonblocking(true).ok()?;
        self.close();
        let stream = Rc::new(stream);
        self.connection = Some(Connection {
            stream: Rc::clone(&stream),
            rest: Vec::new(),
            asked: false,
            unanswered: 0,
            playback: Playback::default(),
            cover: None,
        });
        self.tell_hints(self.hints, None);
        self.connection.is_some().then_some(stream)
    }

    /// Reads some of what the app sent on `stream`, and never more at once: an
    /// app that does not stop writing holds up nothing else.
    pub fn read(&mut self, stream: &Rc<UnixStream>) -> Said {
        let Some(connection) = self
            .connection
            .as_mut()
            .filter(|connection| Rc::ptr_eq(&connection.stream, stream))
        else {
            return Said::Gone;
        };
        let was_controllable = connection.playback.controllable;
        let said = match connection.read(self.background, &mut self.covers) {
            Ok(said) => said,
            Err(error)
                if matches!(error.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) =>
            {
                Said::Nothing
            }
            Err(error) => {
                tracing::warn!("the connection of the app failed: {error}");
                Said::Gone
            }
        };
        if said == Said::Gone {
            self.close();
        } else if self.behind && !was_controllable {
            self.tell_place();
        }
        said
    }

    /// What the app says it plays.
    pub fn playback(&self) -> Playback {
        self.connection
            .as_ref()
            .map(|connection| connection.playback.clone())
            .unwrap_or_default()
    }

    /// The picture of what it plays.
    pub fn cover(&self) -> Option<&Path> {
        self.connection.as_ref()?.cover.as_deref()
    }

    pub fn is_controllable(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.playback.controllable)
    }

    pub fn is_behind(&self) -> bool {
        self.behind
    }

    /// Tells the app that its window has left the screen, or is back.
    pub fn set_behind(&mut self, behind: bool) {
        self.behind = behind;
        self.tell_place();
    }

    fn tell_place(&mut self) {
        if self.is_controllable() {
            self.tell(if self.behind {
                "background"
            } else {
                "foreground"
            });
        }
    }

    /// Passes on what the player asks, and returns whether the app was told.
    pub fn order(&mut self, order: MediaOrder) -> bool {
        let line = match order {
            MediaOrder::Play => "media play",
            MediaOrder::Pause => "media pause",
            MediaOrder::Next => "media next",
            MediaOrder::Previous => "media previous",
        };
        self.is_controllable() && self.tell(line)
    }

    /// Tells an app that asked for it that a pause comes. Returns whether it
    /// was told.
    pub fn announce_pause(&mut self) -> bool {
        if !self.asked() || !self.tell("pause") {
            return false;
        }
        if let Some(connection) = &mut self.connection {
            connection.unanswered += 1;
        }
        true
    }

    pub fn resumed(&mut self) {
        if self.asked() {
            self.tell("resume");
        }
    }

    /// Tells the app what changed in the values it was given.
    pub fn set_hints(&mut self, hints: ControllerHints) {
        let before = std::mem::replace(&mut self.hints, hints);
        self.tell_hints(hints, Some(before));
    }

    fn tell_hints(&mut self, hints: ControllerHints, before: Option<ControllerHints>) {
        if before.is_none_or(|before| before.button_labels != hints.button_labels) {
            self.tell(&format!("button_labels {}", hints.button_labels.as_str()));
        }
        if before.is_none_or(|before| before.confirm_button != hints.confirm_button) {
            self.tell(&format!("confirm_button {}", hints.confirm_button.as_str()));
        }
    }

    fn asked(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.asked)
    }

    /// Sends a line. An app that has stopped reading loses its connection.
    fn tell(&mut self, line: &str) -> bool {
        let Some(connection) = &self.connection else {
            return false;
        };
        let told = (&*connection.stream).write_all(format!("{line}\n").as_bytes());
        if told.is_err() {
            self.close();
        }
        told.is_ok()
    }

    fn close(&mut self) {
        if let Some(connection) = self.connection.take() {
            // Its reader in the event loop then ends too.
            let _ = connection.stream.shutdown(Shutdown::Both);
        }
    }
}

impl Connection {
    fn read(&mut self, background: bool, covers: &mut u32) -> std::io::Result<Said> {
        let mut bytes = [0; LINE_LIMIT];
        let read = (&*self.stream).read(&mut bytes)?;
        if read == 0 {
            return Ok(Said::Gone);
        }
        self.rest.extend_from_slice(&bytes[..read]);
        let mut said = Said::Nothing;
        while let Some(end) = self.rest.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.rest.drain(..=end).collect();
            let line = str::from_utf8(&line[..end]).map_err(|_| ErrorKind::InvalidData)?;
            let (word, value) = line.split_once(' ').unwrap_or((line, ""));
            let playback = &mut self.playback;
            match word {
                "pause-notice" if !self.asked => self.asked = true,
                "ready" if self.unanswered > 0 => {
                    self.unanswered -= 1;
                    if self.unanswered == 0 {
                        said = Said::Ready;
                    }
                }
                "media-control" if background && !playback.controllable => {
                    playback.controllable = true;
                }
                "media-state" if playback.controllable => {
                    playback.state = MediaState::parse(value).ok_or(ErrorKind::InvalidData)?;
                }
                "media-title" if playback.controllable => playback.title = cleaned(value),
                "media-artist" if playback.controllable => playback.artist = cleaned(value),
                "media-cover" if playback.controllable && value.is_empty() => {
                    playback.cover_revision = 0;
                    self.cover = None;
                }
                "media-cover" if playback.controllable => {
                    *covers = covers.wrapping_add(1).max(1);
                    playback.cover_revision = *covers;
                    self.cover = Some(value.into());
                }
                _ => return Err(ErrorKind::InvalidData.into()),
            }
        }
        if self.rest.len() >= LINE_LIMIT {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(said)
    }
}
