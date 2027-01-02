//! The thread that asks the computer: opening a game, or closing one, waits for its answers,
//! which the engine never does.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver as Inbox, Sender};
use std::thread;
use std::time::Duration;

use calloop::channel::Sender as Events;

use crate::source::{
    Controller, ControllerState, Failure, Interruption, Link, Opening, Receiver, Settings, Source,
};

pub enum Command {
    /// Opens the game, in place of the link before.
    Open {
        /// Names this link in what is told of it.
        link: u32,
        opening: Opening,
        settings: Settings,
        receiver: Arc<dyn Receiver>,
        interruption: Interruption,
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
    /// Gives up the last opening.
    opening: Interruption,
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
        Ok(Self {
            commands,
            opening: Interruption::default(),
            ended,
        })
    }

    /// What takes the place of an opening gives it up, rather than wait for it.
    pub fn tell(&mut self, command: Command) {
        match &command {
            Command::Open { interruption, .. } => {
                std::mem::replace(&mut self.opening, interruption.clone()).ask();
            }
            Command::Close | Command::Quit => self.opening.ask(),
            Command::Connect(..) | Command::Send(..) | Command::Disconnect(_) => {}
        }
        if self.commands.send(command).is_err() {
            tracing::error!("the thread of the computer has ended");
        }
    }

    /// Ends the link for good, if it does so within `patience`: the computer may be gone.
    pub fn end(self, patience: Duration) {
        self.opening.ask();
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
                interruption,
            } => {
                // There is one at a time.
                open = None;
                match source.open(opening, &settings, receiver, &interruption) {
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

#[cfg(test)]
mod tests {
    use anyhow::{Result, anyhow, bail};
    use calloop::channel;

    use super::*;
    use crate::source::{Codec, End, Reason};

    /// A computer that never answers.
    struct Silent;

    impl Source for Silent {
        fn open(
            &mut self,
            _opening: Opening,
            _settings: &Settings,
            _receiver: Arc<dyn Receiver>,
            interruption: &Interruption,
        ) -> Result<Box<dyn Link>, Failure> {
            while !interruption.is_asked() {
                thread::sleep(Duration::from_millis(1));
            }
            Err(Failure {
                reason: Reason::NotShown,
                error: anyhow!("given up"),
            })
        }

        fn quit(&mut self) -> Result<(), Failure> {
            Ok(())
        }
    }

    struct Nobody;

    impl Receiver for Nobody {
        fn start(&self, _codec: Codec, _width: u16, _height: u16) {}
        fn picture(&self, _data: Vec<u8>, _whole: bool) -> bool {
            true
        }
        fn sound(&self, _packet: Option<&[u8]>) {}
        fn vibrate(&self, _controller: u8, _low: u16, _high: u16) {}
        fn quality(&self, _good: bool) {}
        fn end(&self, _end: End) {}
    }

    fn open(link: u32) -> Command {
        Command::Open {
            link,
            opening: Opening::Start,
            settings: Settings {
                width: 1280,
                height: 720,
                rate: 60,
                bit_rate: 10_000,
                codecs: vec![Codec::H264],
                slices: 1,
            },
            receiver: Arc::new(Nobody),
            interruption: Interruption::default(),
        }
    }

    #[test]
    fn what_comes_after_an_opening_does_not_wait_for_it() -> Result<()> {
        let (events, answers) = channel::channel::<Answer>();
        let mut links = Links::start(Box::new(Silent), events)?;
        links.tell(open(1));
        links.tell(open(2));
        let Answer::Failed { link: 1, .. } = answers.recv()? else {
            bail!("the first link is still opening");
        };
        links.tell(Command::Close);
        let Answer::Failed { link: 2, .. } = answers.recv()? else {
            bail!("the second link is still opening");
        };
        let Answer::Closed = answers.recv()? else {
            bail!("the link is not closed");
        };
        links.tell(open(3));
        links.tell(Command::Quit);
        let Answer::Failed { link: 3, .. } = answers.recv()? else {
            bail!("the third link is still opening");
        };
        let Answer::Quit(Ok(())) = answers.recv()? else {
            bail!("the game is not closed");
        };
        Ok(())
    }
}
