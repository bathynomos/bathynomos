//! The games of a computer that runs Sunshine.

use std::path::Path;
use std::sync::Arc;

use bathynomos_gamestream::Error;
use bathynomos_gamestream::computer::Computer;
use bathynomos_gamestream::host::{Game, Host};
use bathynomos_gamestream::library::Library;
use bathynomos_gamestream::stream::Stream;

use crate::content::Content;
use crate::source::{
    Controller, ControllerState, Failure, Interruption, Link, Opening, Reason, Receiver, Settings,
    Source,
};

pub struct GameStream {
    library: Arc<Library>,
    computer: Computer,
    title: String,
    number: u32,
}

impl GameStream {
    /// The game `content` of the computer that `directory` holds.
    pub fn new(
        library: &Path,
        directory: &Path,
        content: Content,
    ) -> bathynomos_gamestream::Result<Self> {
        Ok(Self {
            library: Arc::new(Library::load(library)?),
            computer: Computer::load(directory)?,
            title: content.title,
            number: content.number,
        })
    }

    fn play(
        &mut self,
        opening: Opening,
        settings: &Settings,
        receiver: Arc<dyn Receiver>,
        interruption: &Interruption,
    ) -> bathynomos_gamestream::Result<Stream> {
        let host = Host::new(&self.library, &self.computer)?.until(interruption.clone());
        if opening == Opening::Start {
            self.number = find(&host.games()?, self.number, &self.title)
                .ok_or_else(|| Error::Invalid("it does not offer the game".to_owned()))?;
        }
        let library = Arc::clone(&self.library);
        Stream::open(library, &host, self.number, opening, settings, receiver)
    }
}

/// The number of a game now. It changes with the title and the cover: one that is gone is
/// looked for by its title, if a single game has it.
fn find(games: &[Game], number: u32, title: &str) -> Option<u32> {
    if games.iter().any(|game| game.number == number) {
        return Some(number);
    }
    let mut titled = games.iter().filter(|game| game.title == title);
    let found = titled.next()?.number;
    titled.next().is_none().then_some(found)
}

impl Source for GameStream {
    fn open(
        &mut self,
        opening: Opening,
        settings: &Settings,
        receiver: Arc<dyn Receiver>,
        interruption: &Interruption,
    ) -> Result<Box<dyn Link>, Failure> {
        Ok(Box::new(self.play(
            opening,
            settings,
            receiver,
            interruption,
        )?))
    }

    fn quit(&mut self) -> Result<(), Failure> {
        Ok(Host::new(&self.library, &self.computer)?.close(self.number)?)
    }
}

impl Link for Stream {
    fn connect(&mut self, number: u8, controller: Controller) {
        Stream::connect(self, number, controller);
    }

    fn send(&mut self, number: u8, state: ControllerState) {
        Stream::send(self, number, state);
    }

    fn disconnect(&mut self, number: u8) {
        Stream::disconnect(self, number);
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let reason = match &error {
            Error::Unreachable(_) | Error::OtherComputer => Reason::Unreachable,
            Error::NotPaired => Reason::NotPaired,
            Error::OtherGame(_) => Reason::OtherGame,
            Error::NothingOpen => Reason::NothingOpen,
            _ => Reason::NotShown,
        };
        Self {
            reason,
            error: error.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_is_gone_is_found_by_a_title_that_one_game_alone_has() {
        let games = [(1, "Gears"), (2, "Tower"), (3, "Tower")].map(|(number, title)| Game {
            number,
            title: title.to_owned(),
        });
        assert_eq!(find(&games, 3, "Tower"), Some(3));
        assert_eq!(find(&games, 9, "Gears"), Some(1));
        assert_eq!(find(&games, 9, "Tower"), None);
        assert_eq!(find(&games, 9, "Quest"), None);
    }
}
