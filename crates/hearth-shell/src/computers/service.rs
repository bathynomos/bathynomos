//! Finding, pairing, listing, adding and forgetting computers, as the state asks.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use async_channel::Receiver;
use async_io::Timer;
use async_lock::OnceCell;
use futures_util::future::{self, AbortHandle, Abortable, Aborted, Either, LocalBoxFuture};
use futures_util::stream::{self, FuturesUnordered};
use futures_util::{FutureExt as _, StreamExt as _};
use hearth_games::GameId;
use hearth_library::{ComputerGame, WorkDirectory, read_computer_cover};
use tracing::warn;

use super::program::{Found, Offer};
use super::{
    ComputerFailure, ComputerId, Computers, Event, Failure, FoundComputer, OfferedGame,
    PairedComputer, PairingFailure, Request,
};
use crate::importer::Report;
use crate::state::Input;

/// The pause between two looks for the computers of the network.
const FINDING_PAUSE: Duration = Duration::from_secs(10);

/// How many covers are asked for at a time.
const COVERS_AT_ONCE: usize = 4;

/// What a computer offered when the player last opened the page of its games.
struct Listing {
    computer: ComputerId,
    games: Vec<Listed>,
}

struct Listed {
    offer: Offer,
    /// Asked for once, by the page or by what adds the game; none when it has none that the
    /// console shows.
    cover: OnceCell<Option<Cover>>,
}

/// A cover, deleted with its directory.
struct Cover {
    file: PathBuf,
    _directory: WorkDirectory,
}

/// What the service is asked.
enum Asked {
    Request(Request),
    /// To renew the covers of these entries of a computer.
    Covers(ComputerId, Vec<GameId>),
    /// Nothing more: the shell closes.
    End,
}

/// What a piece of work leaves to do once it has ended.
enum Done {
    Nothing,
    /// A pairing under way ended well: it is kept, even if its page closes.
    Paired {
        directory: WorkDirectory,
        again: Option<ComputerId>,
    },
    Listed(Listing),
}

type Work<'a> = Abortable<LocalBoxFuture<'a, Done>>;

/// The work of a page, which ends with it.
#[derive(Default)]
struct Page(Option<AbortHandle>);

impl Page {
    fn close(&mut self) {
        if let Some(work) = self.0.take() {
            work.abort();
        }
    }

    /// Does `work`, in place of what the page did.
    fn open<'a>(&mut self, work: impl Future<Output = Done> + 'a) -> Work<'a> {
        self.close();
        let (handle, registration) = AbortHandle::new_pair();
        self.0 = Some(handle);
        Abortable::new(work.boxed_local(), registration)
    }
}

/// Work that nothing interrupts.
fn whole<'a>(work: impl Future<Output = Done> + 'a) -> Work<'a> {
    Abortable::new(work.boxed_local(), AbortHandle::new_pair().1)
}

impl Computers {
    /// Serves `requests` until the shell closes, and reports the paired computers first.
    pub async fn serve(&self, requests: Receiver<Request>, report: impl Fn(Input)) {
        let report = &report;
        let mut work = FuturesUnordered::new();
        let mut finding = Page::default();
        let mut pairing = Page::default();
        let mut listing = Page::default();
        let mut listed: Option<Arc<Listing>> = None;
        let mut asked = pin!(stream::select(
            requests
                .map(Asked::Request)
                .chain(stream::once(future::ready(Asked::End))),
            self.to_renew
                .clone()
                .map(|(computer, games)| Asked::Covers(computer, games)),
        ));
        self.report_computers(report).await;
        loop {
            let done = async {
                match work.next().await {
                    Some(done) => done,
                    None => future::pending().await,
                }
            };
            let next = match future::select(asked.next(), pin!(done)).await {
                Either::Left((asked, _)) => Either::Left(asked),
                Either::Right((done, _)) => Either::Right(done),
            };
            let request = match next {
                Either::Left(Some(Asked::Request(request))) => request,
                Either::Left(Some(Asked::Covers(computer, games))) => {
                    work.push(whole(self.renew_covers(computer, games, report)));
                    continue;
                }
                Either::Left(Some(Asked::End) | None) => return,
                Either::Right(Ok(Done::Paired { directory, again })) => {
                    work.push(whole(self.keep(directory, again, report)));
                    continue;
                }
                Either::Right(Ok(Done::Listed(offered))) => {
                    let offered = Arc::new(offered);
                    listed = Some(Arc::clone(&offered));
                    work.push(listing.open(self.show(offered, report)));
                    continue;
                }
                Either::Right(Ok(Done::Nothing) | Err(Aborted)) => continue,
            };
            match request {
                Request::Find => work.push(finding.open(self.find(report))),
                Request::StopFinding => finding.close(),
                Request::Pair { address, again } => {
                    work.push(pairing.open(self.pair(address, again, report)));
                }
                Request::StopPairing => pairing.close(),
                Request::Games { computer } => {
                    listed = None;
                    work.push(listing.open(self.list(computer, report)));
                }
                Request::LeaveGames => {
                    listing.close();
                    listed = None;
                }
                Request::Add { computer, games } => {
                    let listed = listed.clone().filter(|listed| listed.computer == computer);
                    work.push(whole(self.add(computer, listed, games, report)));
                }
                Request::Forget { computer } => {
                    work.push(whole(self.forget(computer, report)));
                }
            }
        }
    }

    async fn report_computers(&self, report: impl Fn(Input)) {
        if let Ok(computers) = self.in_library(|library| library.computers()).await {
            report(Input::Computers(Event::Computers(computers)));
        }
    }

    async fn find(&self, report: &impl Fn(Input)) -> Done {
        loop {
            if let Ok(found) = self.program.find().await
                && let Ok(paired) = self.in_library(|library| library.computers()).await
            {
                let mut computers = Vec::with_capacity(found.len());
                for found in found {
                    computers.push(FoundComputer {
                        paired: self.recognised(&found, &paired).await,
                        name: found.name,
                        address: found.address,
                    });
                }
                report(Input::Computers(Event::Found(computers)));
            }
            Timer::after(FINDING_PAUSE).await;
        }
    }

    /// Which paired computer one of the network is. One that has the name of a paired one at
    /// another address is asked: the network may have given it that address since.
    async fn recognised(&self, found: &Found, paired: &[PairedComputer]) -> Option<ComputerId> {
        let same_name = |computer: &&PairedComputer| computer.name == found.name;
        let is_there = |computer: &PairedComputer| computer.address.ip() == found.address.ip();
        for computer in paired.iter().filter(same_name) {
            if is_there(computer) {
                return Some(computer.id);
            }
            if self.open_game(computer.id, false).await.is_ok() {
                let now = self
                    .in_library({
                        let id = computer.id;
                        move |library| library.computer(&id)
                    })
                    .await;
                if now.is_ok_and(|now| now.as_ref().is_some_and(is_there)) {
                    return Some(computer.id);
                }
            }
        }
        None
    }

    /// Pairs with a computer, with new digits each time that nobody typed them.
    async fn pair(
        &self,
        address: SocketAddr,
        again: Option<ComputerId>,
        report: &impl Fn(Input),
    ) -> Done {
        let digits = |digits| report(Input::Computers(Event::Digits(digits)));
        let failure = loop {
            let directory = self.in_library(|library| library.work_directory()).await;
            let Ok(directory) = directory else {
                break PairingFailure::Other;
            };
            let paired = self.program.pair(address, directory.path(), digits).await;
            match paired {
                Ok(()) => return Done::Paired { directory, again },
                Err(Failure::Expired) => {}
                Err(Failure::Unreachable) => break PairingFailure::Unreachable,
                Err(Failure::WrongDigits) => break PairingFailure::WrongDigits,
                Err(Failure::NotPaired | Failure::OtherComputer | Failure::Other) => {
                    break PairingFailure::Other;
                }
            }
        };
        report(Input::Computers(Event::PairingFailed(failure)));
        Done::Nothing
    }

    async fn keep(
        &self,
        directory: WorkDirectory,
        again: Option<ComputerId>,
        report: &impl Fn(Input),
    ) -> Done {
        let kept = self
            .in_library(move |library| library.keep_computer(directory, again))
            .await;
        match kept {
            Ok(computer) => {
                self.report_computers(report).await;
                report(Input::Computers(Event::Paired(computer.id)));
            }
            Err(_) => report(Input::Computers(Event::PairingFailed(
                PairingFailure::Other,
            ))),
        }
        Done::Nothing
    }

    async fn list(&self, computer: ComputerId, report: &impl Fn(Input)) -> Done {
        let offers = async {
            self.open_game(computer, false).await?;
            self.offers(computer).await
        };
        let failure = match offers.await {
            Ok(offers) => {
                let listed = offers.into_iter().map(|offer| Listed {
                    offer,
                    cover: OnceCell::new(),
                });
                return Done::Listed(Listing {
                    computer,
                    games: listed.collect(),
                });
            }
            // The one that took its address says nothing of this one.
            Err(Failure::Unreachable | Failure::OtherComputer) => ComputerFailure::Unreachable,
            Err(Failure::NotPaired) => ComputerFailure::NotPaired,
            Err(Failure::WrongDigits | Failure::Expired | Failure::Other) => ComputerFailure::Other,
        };
        report(Input::Computers(Event::Offered {
            computer,
            games: Err(failure),
        }));
        Done::Nothing
    }

    /// Shows what a computer offers, then each cover.
    async fn show(&self, listing: Arc<Listing>, report: &impl Fn(Input)) -> Done {
        let computer = listing.computer;
        let entries = self
            .in_library(move |library| library.computer_games(&computer))
            .await
            .unwrap_or_default();
        let games = listing.games.iter().map(|game| OfferedGame {
            number: game.offer.number,
            title: game.offer.title.clone(),
            added: entries
                .iter()
                .any(|entry| entry.number == game.offer.number),
        });
        report(Input::Computers(Event::Offered {
            computer,
            games: Ok(games.collect()),
        }));
        stream::iter(&listing.games)
            .for_each_concurrent(COVERS_AT_ONCE, |game| async move {
                if let Some(cover) = self.cover_of(computer, game).await {
                    report(Input::Computers(Event::Cover {
                        computer,
                        number: game.offer.number,
                        file: cover.file.clone(),
                    }));
                }
            })
            .await;
        Done::Nothing
    }

    async fn cover_of<'a>(&self, computer: ComputerId, game: &'a Listed) -> Option<&'a Cover> {
        game.cover
            .get_or_init(|| self.cover(computer, game.offer.number))
            .await
            .as_ref()
    }

    /// The cover that a computer gives a game; none when the console cannot show it.
    async fn cover(&self, computer: ComputerId, number: u32) -> Option<Cover> {
        let asked = async {
            let directory = self.in_library(|library| library.work_directory()).await?;
            let computer = self.library.computer_dir(&computer);
            let file = self
                .program
                .cover(&computer, number, directory.path())
                .await?;
            let cover = Cover {
                file,
                _directory: directory,
            };
            let shown = self.read(&cover).await?.is_some();
            Ok::<_, Failure>(shown.then_some(cover))
        };
        asked.await.ok().flatten()
    }

    async fn read(&self, cover: &Cover) -> Result<Option<Vec<u8>>, Failure> {
        let file = cover.file.clone();
        self.in_library(move |_| Ok(read_computer_cover(&file)?))
            .await
    }

    async fn add(
        &self,
        computer: ComputerId,
        listed: Option<Arc<Listing>>,
        numbers: Vec<u32>,
        report: &impl Fn(Input),
    ) -> Done {
        let asked = listed.iter().flat_map(|listed| &listed.games);
        let asked = asked.filter(|game| numbers.contains(&game.offer.number));
        let games: Vec<_> = stream::iter(asked)
            .map(|game| async move {
                let cover = match self.cover_of(computer, game).await {
                    Some(cover) => self.read(cover).await.ok().flatten(),
                    None => None,
                };
                ComputerGame {
                    number: game.offer.number,
                    title: game.offer.title.clone(),
                    cover,
                }
            })
            .buffered(COVERS_AT_ONCE)
            .collect()
            .await;
        let (added, additions) = async_channel::unbounded();
        let adding = self.in_library(move |library| {
            library.add_computer_games(&computer, &games, |game| {
                // Received until the end, below.
                let _ = added.try_send(game);
            })
        });
        let mut count = 0;
        let counting = async {
            while let Ok(game) = additions.recv().await {
                report(Input::Import(Report::Imported(game)));
                count += 1;
            }
        };
        let (outcome, ()) = future::join(adding, counting).await;
        if outcome.is_err() {
            warn!(count, asked = numbers.len(), "not every game was added");
        }
        report(Input::Computers(Event::Added {
            computer,
            games: count,
        }));
        Done::Nothing
    }

    async fn forget(&self, computer: ComputerId, report: &impl Fn(Input)) -> Done {
        let (removed, removals) = async_channel::unbounded();
        let forgetting = self.in_library(move |library| {
            library.forget_computer(&computer, |game| {
                let _ = removed.try_send(game);
            })
        });
        let reporting = async {
            while let Ok(id) = removals.recv().await {
                report(Input::Import(Report::Removed { id, kept: None }));
            }
        };
        // What fails is logged, and the computers still there say it.
        let _ = future::join(forgetting, reporting).await;
        self.report_computers(report).await;
        Done::Nothing
    }

    /// Gives entries that have another number the cover that came with it.
    async fn renew_covers(
        &self,
        computer: ComputerId,
        games: Vec<GameId>,
        report: &impl Fn(Input),
    ) -> Done {
        for game in games {
            let entry = self.in_library(move |library| library.computer_game(&game));
            let Ok(Some(entry)) = entry.await else {
                continue;
            };
            let Some(cover) = self.cover(computer, entry.number).await else {
                continue;
            };
            let Ok(Some(cover)) = self.read(&cover).await else {
                continue;
            };
            let renewed = self
                .in_library(move |library| library.set_computer_cover(&game, &cover))
                .await;
            if let Ok(Some(game)) = renewed {
                report(Input::Import(Report::Imported(game)));
            }
        }
        Done::Nothing
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use async_channel::Sender;
    use async_io::block_on;

    use super::super::test_computer::{ADDRESS, PNG, TestResult, World};
    use super::*;

    /// What a test does with the service, which runs meanwhile.
    struct Session {
        requests: Sender<Request>,
        reports: Receiver<Input>,
    }

    impl Session {
        fn ask(&self, request: Request) -> TestResult {
            Ok(self.requests.try_send(request)?)
        }

        async fn next(&self) -> TestResult<Input> {
            let late = async {
                Timer::after(Duration::from_secs(20)).await;
                Err("no report".into())
            };
            let next = async { Ok(self.reports.recv().await?) };
            future::select(Box::pin(next), Box::pin(late))
                .await
                .factor_first()
                .0
        }

        async fn event(&self) -> TestResult<Event> {
            match self.next().await? {
                Input::Computers(event) => Ok(event),
                other => Err(format!("{other:?}").into()),
            }
        }

        /// Nothing more is reported for a while.
        async fn silence(&self) -> TestResult {
            Timer::after(Duration::from_millis(100)).await;
            match self.reports.try_recv() {
                Err(_) => Ok(()),
                Ok(input) => Err(format!("{input:?}").into()),
            }
        }
    }

    /// Runs `test` with the service of `world`, once it has reported its computers.
    fn serve(world: &World, test: impl AsyncFnOnce(Session) -> TestResult) -> TestResult {
        let (requests, asked) = async_channel::unbounded();
        let (reported, reports) = async_channel::unbounded();
        let service = world.computers.serve(asked, |input| {
            let _ = reported.try_send(input);
        });
        let session = Session { requests, reports };
        let tested = async {
            let paired = world.library.computers()?;
            assert_eq!(session.event().await?, Event::Computers(paired));
            test(session).await
        };
        match block_on(future::select(Box::pin(tested), Box::pin(service))) {
            Either::Left((tested, _)) => tested,
            Either::Right(((), tested)) => block_on(tested),
        }
    }

    fn pair(address: &str) -> TestResult<Request> {
        Ok(Request::Pair {
            address: address.parse()?,
            again: None,
        })
    }

    #[test]
    fn a_pairing_shows_digits_then_the_computer() -> TestResult {
        let world = World::new()?;
        serve(&world, async |session| {
            session.ask(pair(ADDRESS)?)?;
            assert_eq!(session.event().await?, Event::Digits("0001".to_owned()));
            world.tell("typed", "")?;
            let paired = match session.event().await? {
                Event::Computers(computers) => computers,
                other => return Err(format!("{other:?}").into()),
            };
            assert_eq!(paired.len(), 1);
            assert_eq!(session.event().await?, Event::Paired(paired[0].id));
            assert_eq!(world.library.computers()?, paired);
            Ok(())
        })
    }

    #[test]
    fn digits_that_expire_are_replaced() -> TestResult {
        let world = World::new()?;
        world.tell("fail-pair", "7")?;
        world.tell("once-pair", "")?;
        serve(&world, async |session| {
            session.ask(pair(ADDRESS)?)?;
            for digits in ["0001", "0002"] {
                assert_eq!(session.event().await?, Event::Digits(digits.to_owned()));
            }
            assert_eq!(world.work_left()?, 1);
            Ok(())
        })
    }

    #[test]
    fn a_pairing_that_fails_says_why() -> TestResult {
        let world = World::new()?;
        serve(&world, async |session| {
            for (status, failure) in [
                ("3", PairingFailure::Unreachable),
                ("6", PairingFailure::WrongDigits),
                ("1", PairingFailure::Other),
            ] {
                world.tell("fail-pair", status)?;
                session.ask(pair(ADDRESS)?)?;
                assert!(matches!(session.event().await?, Event::Digits(_)));
                assert_eq!(session.event().await?, Event::PairingFailed(failure));
            }
            assert_eq!(world.work_left()?, 0);
            assert_eq!(world.library.computers()?, []);
            Ok(())
        })
    }

    #[test]
    fn a_pairing_ends_with_its_page() -> TestResult {
        let world = World::new()?;
        serve(&world, async |session| {
            session.ask(pair(ADDRESS)?)?;
            assert!(matches!(session.event().await?, Event::Digits(_)));
            session.ask(Request::StopPairing)?;
            session.silence().await?;
            assert_eq!(world.work_left()?, 0);
            world.tell("typed", "")?;
            session.silence().await?;
            assert_eq!(world.library.computers()?, []);
            Ok(())
        })
    }

    #[test]
    fn computers_of_the_network_are_known_when_paired() -> TestResult {
        let world = World::new()?;
        let paired = Some(world.pair(true)?.id);
        world.tell(
            "say-find",
            r#"[{"name":"Desktop","address":"192.0.2.7:47989"},{"name":"\u202e","address":"192.0.2.8:47989"}]"#,
        )?;
        let expected = |address: &str| {
            Ok::<_, std::net::AddrParseError>(Event::Found(vec![
                FoundComputer {
                    name: "Desktop".to_owned(),
                    address: address.parse()?,
                    paired,
                },
                FoundComputer {
                    name: "192.0.2.8".to_owned(),
                    address: "192.0.2.8:47989".parse()?,
                    paired: None,
                },
            ]))
        };
        serve(&world, async |session| {
            session.ask(Request::Find)?;
            assert_eq!(session.event().await?, expected("192.0.2.7:47989")?);
            assert_eq!(world.asked()?, ["find"]);

            // The network gave it another address.
            world.tell("address", "192.0.2.9:47984")?;
            let found = r#"[{"name":"Desktop","address":"192.0.2.9:47989"},{"name":"","address":"192.0.2.8:47989"}]"#;
            world.tell("say-find", found)?;
            session.ask(Request::Find)?;
            assert_eq!(session.event().await?, expected("192.0.2.9:47989")?);

            session.ask(Request::StopFinding)?;
            session.silence().await
        })
    }

    #[test]
    fn another_computer_of_the_same_name_is_not_the_paired_one() -> TestResult {
        let world = World::new()?;
        world.pair(true)?;
        world.tell("asleep", "")?;
        let found = r#"[{"name":"Desktop","address":"192.0.2.9:47989"}]"#;
        world.tell("say-find", found)?;
        serve(&world, async |session| {
            session.ask(Request::Find)?;
            match session.event().await? {
                Event::Found(found) if found.len() == 1 && found[0].paired.is_none() => Ok(()),
                other => Err(format!("{other:?}").into()),
            }
        })
    }

    #[test]
    fn games_are_listed_with_their_covers() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        world.add(computer, 2, "Racer")?;
        world.tell(
            "games",
            r#"[{"number":2,"title":"Racer"},{"number":3,"title":"Star\u0007 Puzzle"},
                {"number":4,"title":" "},{"number":2,"title":"Again"}]"#
                .replace('\n', ""),
        )?;
        world.tell("covers/2", PNG)?;
        world.tell("covers/3", "not an image")?;
        serve(&world, async |session| {
            session.ask(Request::Games { computer })?;
            let offered = |number, title: &str, added| OfferedGame {
                number,
                title: title.to_owned(),
                added,
            };
            let games = vec![offered(2, "Racer", true), offered(3, "Star Puzzle", false)];
            let expected = Event::Offered {
                computer,
                games: Ok(games),
            };
            assert_eq!(session.event().await?, expected);
            let file = match session.event().await? {
                Event::Cover {
                    number: 2, file, ..
                } => file,
                other => return Err(format!("{other:?}").into()),
            };
            assert_eq!(fs::read(&file)?, PNG);
            session.silence().await?;
            session.ask(Request::LeaveGames)?;
            session.silence().await?;
            assert!(!file.exists());
            assert_eq!(world.work_left()?, 0);
            Ok(())
        })
    }

    #[test]
    fn a_computer_that_cannot_be_asked_says_why() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        serve(&world, async |session| {
            for (question, status, failure) in [
                ("status", "3", ComputerFailure::Unreachable),
                ("status", "5", ComputerFailure::Unreachable),
                ("status", "4", ComputerFailure::NotPaired),
                ("games", "4", ComputerFailure::NotPaired),
                ("games", "1", ComputerFailure::Other),
            ] {
                world.tell(&format!("fail-{question}"), status)?;
                session.ask(Request::Games { computer })?;
                let games = Err(failure);
                let expected = Event::Offered { computer, games };
                assert_eq!(session.event().await?, expected, "{question} {status}");
                world.forget(&format!("fail-{question}"))?;
            }
            assert!(!world.asked()?.contains(&"wake".to_owned()));
            Ok(())
        })
    }

    #[test]
    fn answers_that_make_no_sense_are_failures() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        let endless = format!("[{}]", "0,".repeat(1024 * 1024));
        serve(&world, async |session| {
            for answer in ["", "{}", "[{\"number\":-1,\"title\":\"a\"}]", &endless] {
                world.tell("say-games", answer)?;
                session.ask(Request::Games { computer })?;
                let games = Err(ComputerFailure::Other);
                assert_eq!(session.event().await?, Event::Offered { computer, games });
            }
            Ok(())
        })
    }

    #[test]
    fn games_are_added_even_once_their_page_closes() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        world.tell("covers/2", PNG)?;
        serve(&world, async |session| {
            session.ask(Request::Games { computer })?;
            assert!(matches!(session.event().await?, Event::Offered { .. }));
            // Neither the third, which has no cover, nor one that is not offered fails.
            let games = vec![2, 3, 40];
            session.ask(Request::Add { computer, games })?;
            session.ask(Request::LeaveGames)?;
            let mut imported = Vec::new();
            let added = loop {
                match session.next().await? {
                    Input::Import(Report::Imported(game)) => imported.push(game),
                    Input::Computers(Event::Cover { .. }) => {}
                    other => break other,
                }
            };
            assert_eq!(added, Input::Computers(Event::Added { computer, games: 2 }));
            let titles: Vec<_> = imported.iter().map(|game| game.title.as_str()).collect();
            assert_eq!(titles, ["Racer", "Puzzle"]);
            let cover = imported[0].cover.as_ref().ok_or("no cover")?;
            assert_eq!(fs::read(cover)?, PNG);
            assert_eq!(imported[1].cover, None);
            assert_eq!(world.work_left()?, 0);
            Ok(())
        })
    }

    #[test]
    fn an_entry_with_a_new_number_gets_its_new_cover() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        let game = world.add(computer, 9, "Racer")?;
        world.tell("covers/2", PNG)?;
        serve(&world, async |session| {
            session.ask(Request::Games { computer })?;
            let renewed = loop {
                match session.next().await? {
                    Input::Import(Report::Imported(game)) => break game,
                    Input::Computers(Event::Offered { .. } | Event::Cover { .. }) => {}
                    other => return Err(format!("{other:?}").into()),
                }
            };
            assert_eq!(renewed.id, game);
            assert_eq!(fs::read(renewed.cover.ok_or("no cover")?)?, PNG);
            assert_eq!(world.number(&game)?, 2);
            Ok(())
        })
    }

    #[test]
    fn a_forgotten_computer_goes_with_its_games() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        let game = world.add(computer, 2, "Racer")?;
        serve(&world, async |session| {
            session.ask(Request::Forget { computer })?;
            let removed = Report::Removed {
                id: game,
                kept: None,
            };
            assert_eq!(session.next().await?, Input::Import(removed));
            assert_eq!(session.event().await?, Event::Computers(Vec::new()));
            assert!(world.library.games()?.is_empty());
            // Its page may still ask.
            let games = vec![2];
            session.ask(Request::Add { computer, games })?;
            assert_eq!(session.event().await?, Event::Added { computer, games: 0 });
            Ok(())
        })
    }
}
