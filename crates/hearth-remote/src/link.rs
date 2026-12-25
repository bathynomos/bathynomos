//! The thread that asks the computer: opening a game, or closing one, waits for its answers,
//! which the engine never does.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver as Inbox, Sender};
use std::thread;
use std::time::Duration;

use calloop::channel::Sender as Events;

use crate::source::{
    Controller, ControllerState, Failure, Link, Opening, Receiver, Settings, Source,
};

pub enum Command {
    /// Opens the game, in place of the link before.
    Open {
        /// Names this link in what is told of it.
        link: u32,
        opening: Opening,
        settings: Settings,
        receiver: Arc<dyn Receiver>,
    },
    Connect(u8, Controller),
    Send(u8, ControllerState),
    Disconnect(u8),
    /// Ends the link, and leaves the game open.
    Close,
    /// Ends the link, then closes the game on the computer.
    Quit,
}

/// The answer to a command that has one.
pub enum Answer {
    Opened { link: u32 },
    Failed { link: u32, failure: Failure },
    Closed,
    Quit(Result<(), Failure>),
}

pub struct Links {
    commands: Sender<Command>,
    /// Closed when the thread ends.
    ended: Inbox<()>,
}

impl Links {
    pub fn start<E: From<Answer> + Send + 'static>(
        source: Box<dyn Source>,
        events: Events<E>,
    ) -> io::Result<Self> {
        let (commands, inbox) = mpsc::channel();
        let (ending, ended) = mpsc::channel();
        thread::Builder::new()
            .name("computer".to_owned())
            .spawn(move || {
                run(source, inbox, |answer| {
                    // The engine is ending when it no longer listens.
                    let _ = events.send(answer.into());
                });
                drop(ending);
            })?;
        Ok(Self { commands, ended })
    }

    pub fn tell(&self, command: Command) {
        if self.commands.send(command).is_err() {
            tracing::error!("the thread of the computer has ended");
        }
    }

    /// Ends the link for good, if it does so within `patience`: the computer may be gone.
    pub fn end(self, patience: Duration) {
        drop(self.commands);
        if self.ended.recv_timeout(patience) == Err(mpsc::RecvTimeoutError::Timeout) {
            tracing::warn!("leaving without the answer of the computer");
        }
    }
}

fn run(mut source: Box<dyn Source>, commands: Inbox<Command>, answer: impl Fn(Answer)) {
    let mut open: Option<Box<dyn Link>> = None;
    for command in commands {
        match command {
            Command::Open {
                link,
                opening,
                settings,
                receiver,
            } => {
                // There is one at a time.
                open = None;
                match source.open(opening, &settings, receiver) {
                    Ok(opened) => {
                        open = Some(opened);
                        answer(Answer::Opened { link });
                    }
                    Err(failure) => answer(Answer::Failed { link, failure }),
                }
            }
            Command::Connect(number, controller) => {
                if let Some(link) = &mut open {
                    link.connect(number, controller);
                }
            }
            Command::Send(number, state) => {
                if let Some(link) = &mut open {
                    link.send(number, state);
                }
            }
            Command::Disconnect(number) => {
                if let Some(link) = &mut open {
                    link.disconnect(number);
                }
            }
            Command::Close => {
                open = None;
                answer(Answer::Closed);
            }
            Command::Quit => {
                open = None;
                answer(Answer::Quit(source.quit()));
            }
        }
    }
}
