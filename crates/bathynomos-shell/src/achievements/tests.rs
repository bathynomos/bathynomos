use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use bathynomos_achievements::talk::{self, SignedIn};
use bathynomos_achievements::watch::Session;
use bathynomos_library::{AchievementCount, GameTypes, Interrupt, Place};
use tempfile::TempDir;

use super::*;

type Error = Box<dyn std::error::Error>;
type TestResult = Result<(), Error>;

const TOKEN: &str = "token";

/// A service that knows a game by the title of its file, and whose game has the achievements
/// 1 and 2.
#[derive(Default)]
struct Server {
    /// What was asked, in order.
    asked: Vec<String>,
    /// How each conversation ends, [`End::Done`] once there are no more.
    ends: Vec<End>,
    /// It answers nothing until the conversation is cancelled, but for the first thing asked.
    hangs: bool,
    /// The picture it does not have.
    lacks: Option<&'static str>,
}

type Fake = Rc<RefCell<Server>>;

impl Service for Fake {
    async fn identify(
        &self,
        _: SystemId,
        content: &Path,
        _: Option<&Path>,
        cancelled: impl Future<Output = ()>,
    ) -> bathynomos_games::Result<Option<String>> {
        let content = fs::read_to_string(content)?;
        self.borrow_mut().asked.push(format!("identify {content}"));
        if self.borrow().hangs {
            cancelled.await;
            return Err(bathynomos_games::Error::Cancelled);
        }
        match &*content {
            "unknown" => Ok(None),
            "damaged" => Err(bathynomos_games::Error::Ending),
            _ => Ok(Some(content)),
        }
    }

    async fn talk(
        &self,
        task: &Task,
        directory: &Path,
        mut tell: impl FnMut(Answer),
        cancelled: impl Future<Output = ()>,
    ) -> bathynomos_games::Result<End> {
        let end = {
            let ends = &mut self.borrow_mut().ends;
            if ends.is_empty() {
                End::Done
            } else {
                ends.remove(0)
            }
        };
        let mut answers = Vec::new();
        if let Account::Password { user, .. } = &task.account {
            answers.push((
                format!("sign in {user}"),
                Some(Answer::SignedIn(SignedIn {
                    user: user.clone(),
                    name: user.clone(),
                    token: TOKEN.to_owned(),
                })),
            ));
        }
        for unlock in &task.unlocks {
            let sent = Answer::Sent {
                achievement: unlock.achievement,
                accepted: true,
            };
            answers.push((format!("unlock {}", unlock.achievement), Some(sent)));
        }
        for digest in &task.games {
            answers.push((format!("list {digest}"), Some(Answer::Game(list(digest)))));
        }
        for name in &task.pictures {
            let has = self.borrow().lacks != Some(name);
            if has {
                fs::write(directory.join(format!("{name}.png")), "")?;
            }
            let answer = has.then(|| Answer::Picture(name.clone()));
            answers.push((format!("picture {name}"), answer));
        }
        for (asked, answer) in answers {
            self.borrow_mut().asked.push(asked);
            if end != End::Done {
                return Ok(end);
            }
            answer.into_iter().for_each(&mut tell);
            if self.borrow().hangs {
                cancelled.await;
                return Err(bathynomos_games::Error::Cancelled);
            }
        }
        Ok(end)
    }
}

fn list(digest: &str) -> talk::Game {
    let achievement = |id: u32| talk::Achievement {
        id,
        title: format!("Title {id}"),
        description: String::new(),
        condition: format!("0xH0010={id}"),
        picture: format!("p{id}"),
    };
    talk::Game {
        digest: digest.to_owned(),
        achievements: vec![achievement(1), achievement(2)],
        unlocked: Vec::new(),
    }
}

/// A console whose player turned achievements on, with a network and no game in front.
struct Console {
    keeper: Keeper<Fake, Box<dyn Fn(Report)>>,
    server: Fake,
    reports: Rc<RefCell<Vec<Report>>>,
    player: ProfileId,
    situation: Situation,
    commands: Receiver<Command>,
    ask: Sender<Command>,
    dir: TempDir,
}

impl Console {
    fn new(games: &[&str]) -> Result<Self, Error> {
        let dir = tempfile::tempdir()?;
        let library = Library::open(
            dir.path(),
            &dir.path().join("catalog"),
            Path::new(bathynomos_library::DISC_READER),
        )?;
        let player = library.create_profile("cat")?.id;
        assert!(library.show_achievements(&player, true)?);
        let pictures = dir.path().join("pictures");
        fs::create_dir(&pictures)?;
        let (server, reports) = (Fake::default(), Rc::<RefCell<Vec<_>>>::default());
        let told = Rc::clone(&reports);
        let report: Box<dyn Fn(Report)> = Box::new(move |report| told.borrow_mut().push(report));
        let mut keeper = Keeper::new(Arc::new(library), Rc::clone(&server), pictures, report);
        let situation = Situation {
            player: Some(player),
            is_online: true,
            is_playing: false,
        };
        keeper.obey(Command::Follow(situation));
        let (ask, commands) = async_channel::unbounded();
        let console = Self {
            keeper,
            server,
            reports,
            player,
            situation,
            commands,
            ask,
            dir,
        };
        console.import(games)?;
        Ok(console)
    }

    /// Whose player is signed in as `ada`, too.
    fn signed_in(games: &[&str]) -> Result<Self, Error> {
        let mut console = Self::new(games)?;
        console.obey(console.sign_in());
        console.settle();
        console.server.borrow_mut().asked.clear();
        console.reports.borrow_mut().clear();
        Ok(console)
    }

    fn import(&self, games: &[&str]) -> TestResult {
        if games.is_empty() {
            return Ok(());
        }
        let drive = tempfile::tempdir_in(self.dir.path())?;
        for game in games {
            fs::write(drive.path().join(format!("{game}.gba")), game)?;
        }
        let library = &self.keeper.library;
        let interrupt = Interrupt::new();
        let types = GameTypes::known(&[SystemId::Gba]);
        let found = library
            .scan(&[drive.path().to_owned()], &types, &interrupt, |_| {})?
            .ok_or("the scan was interrupted")?;
        let report = library.import(&found.games, Place::Console, &interrupt, |_| {});
        assert_eq!(report.imported.len(), games.len());
        Ok(())
    }

    fn sign_in(&self) -> Command {
        Command::SignIn(
            self.player,
            Account::Password {
                user: "ada".to_owned(),
                password: "secret".to_owned(),
            },
        )
    }

    fn unlock(&self, achievements: &[u32]) -> TestResult {
        let session = Session {
            user: "ada".to_owned(),
            digest: "a".to_owned(),
        };
        let unlocked: Vec<_> = achievements.iter().map(|&id| (id, 1_000)).collect();
        self.keeper
            .library
            .record_unlocks(&self.player, &session, &unlocked)?;
        Ok(())
    }

    fn waiting(&self) -> Result<usize, Error> {
        Ok(self.keeper.library.unlocks_to_send(&self.player)?.len())
    }

    fn obey(&mut self, command: Command) {
        self.keeper.obey(command);
    }

    /// Does all there is to do, as a console that nothing happens on, and returns what was
    /// asked of the service.
    fn settle(&mut self) -> Vec<String> {
        while let Some(work) = self.keeper.next_work() {
            async_io::block_on(self.keeper.work(work, &self.commands));
        }
        std::mem::take(&mut self.server.borrow_mut().asked)
    }
}

#[test]
fn signing_in_fetches_the_lists_then_the_pictures() -> TestResult {
    let mut console = Console::new(&["a", "unknown"])?;
    assert_eq!(
        console.settle(),
        [""; 0],
        "nothing is asked without an account"
    );
    console.obey(console.sign_in());
    let mut asked = console.settle();
    asked[1..3].sort_unstable();
    assert_eq!(
        asked,
        [
            "sign in ada",
            "identify a",
            "identify unknown",
            "list a",
            "picture p1",
            "picture p2"
        ]
    );
    let player = console.player;
    assert_eq!(
        console.reports.borrow()[..],
        [
            Report::SignedIn(player, Ok(())),
            Report::Changed(player),
            Report::Changed(player),
        ]
    );
    assert_eq!(
        console.keeper.library.profile_achievement_count(&player)?,
        AchievementCount {
            unlocked: 0,
            total: 2
        }
    );
    console.import(&["b"])?;
    assert_eq!(console.settle(), ["identify b", "list b"]);
    Ok(())
}

#[test]
fn unlocks_go_first_once_there_is_a_network_and_no_game_in_front() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[2, 1])?;
    console.import(&["b"])?;
    let situation = console.situation;
    for (off, asked) in [
        (
            Situation {
                is_playing: true,
                ..situation
            },
            &[][..],
        ),
        (
            Situation {
                player: None,
                ..situation
            },
            &[],
        ),
        (
            Situation {
                is_online: false,
                ..situation
            },
            &["identify b"],
        ),
    ] {
        console.obey(Command::Follow(off));
        assert_eq!(console.settle(), asked);
        assert_eq!(console.waiting()?, 2);
    }
    console.obey(Command::Follow(situation));
    assert_eq!(console.settle(), ["unlock 2", "unlock 1", "list b"]);
    assert_eq!(console.waiting()?, 0);
    Ok(())
}

#[test]
fn a_game_that_comes_to_the_front_ends_the_work_and_keeps_what_came() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[1, 2])?;
    console.server.borrow_mut().hangs = true;
    console.ask.try_send(Command::Look)?;
    console.ask.try_send(Command::Follow(Situation {
        is_playing: true,
        ..console.situation
    }))?;
    assert_eq!(console.settle(), ["unlock 1"]);
    assert_eq!(console.waiting()?, 1);
    assert!(
        console.keeper.wait.is_none(),
        "the service did nothing wrong"
    );

    console.import(&["b"])?;
    console.obey(Command::Follow(Situation {
        is_online: false,
        ..console.situation
    }));
    console
        .ask
        .try_send(Command::Follow(Situation::default()))?;
    assert_eq!(console.settle(), ["identify b"]);
    console.server.borrow_mut().hangs = false;
    console.obey(Command::Follow(console.situation));
    assert_eq!(console.settle(), ["unlock 2", "identify b", "list b"]);
    Ok(())
}

#[test]
fn a_service_that_does_not_answer_is_left_alone_longer_each_time() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[1])?;
    let length = |console: &Console| console.keeper.wait.map(|wait| wait.length);
    for (end, expected) in [
        (End::Unreachable, FIRST_WAIT),
        (End::Busy, FIRST_WAIT * 2),
        (End::Outdated, LONGEST_WAIT),
        (End::Busy, LONGEST_WAIT),
    ] {
        console.server.borrow_mut().ends.push(end);
        assert_eq!(console.settle(), ["unlock 1"]);
        assert_eq!(length(&console), Some(expected));
        assert_eq!(console.settle(), [""; 0]);
        if let Some(wait) = &mut console.keeper.wait {
            wait.until = Instant::now();
        }
    }
    assert_eq!(console.settle(), ["unlock 1"]);
    assert_eq!(length(&console), None);
    Ok(())
}

#[test]
fn another_player_does_not_wait() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[1])?;
    console.server.borrow_mut().ends.push(End::Unconfirmed);
    assert_eq!(console.settle(), ["unlock 1"]);
    assert!(console.keeper.wait.is_some());
    console.obey(Command::Follow(Situation {
        player: Some(ProfileId::generate()),
        ..console.situation
    }));
    assert!(console.keeper.wait.is_none());
    Ok(())
}

#[test]
fn a_network_that_comes_back_ends_the_wait() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[1])?;
    console.server.borrow_mut().ends.push(End::Unreachable);
    assert_eq!(console.settle(), ["unlock 1"]);
    let online = console.situation;
    console.obey(Command::Follow(online));
    assert_eq!(console.settle(), [""; 0]);
    for is_online in [false, true] {
        console.obey(Command::Follow(Situation {
            is_online,
            ..online
        }));
    }
    assert_eq!(console.settle(), ["unlock 1"]);
    Ok(())
}

#[test]
fn a_refused_account_asks_nothing_more_and_keeps_its_unlocks() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[1])?;
    console.server.borrow_mut().ends.push(End::Refused);
    assert_eq!(console.settle(), ["unlock 1"]);
    let player = console.player;
    assert_eq!(console.reports.borrow()[..], [Report::Changed(player)]);
    let account = console.keeper.library.achievement_account(&player)?;
    assert!(account.is_some_and(|account| account.access.is_none()));
    assert_eq!(console.waiting()?, 1);
    console.obey(console.sign_in());
    assert_eq!(console.settle(), ["sign in ada", "unlock 1", "list a"]);
    Ok(())
}

#[test]
fn a_sign_in_tells_why_it_failed_unless_the_player_gave_up() -> TestResult {
    let mut console = Console::new(&[])?;
    let player = console.player;
    console.server.borrow_mut().ends.push(End::Unconfirmed);
    console.obey(console.sign_in());
    assert_eq!(console.settle(), ["sign in ada"]);
    let refused = Err(NotSignedIn::Service(End::Unconfirmed));
    assert_eq!(console.reports.take(), [Report::SignedIn(player, refused)]);

    console.server.borrow_mut().hangs = true;
    console.obey(console.sign_in());
    console.ask.try_send(Command::StopSigningIn)?;
    assert_eq!(console.settle(), ["sign in ada"]);
    assert!(console.reports.borrow().is_empty());
    assert_eq!(console.keeper.library.achievement_account(&player)?, None);
    Ok(())
}

#[test]
fn signing_out_calls_off_a_sign_in() -> TestResult {
    let mut console = Console::new(&[])?;
    let player = console.player;
    console.obey(console.sign_in());
    console.obey(Command::SignOut(player));
    assert_eq!(console.settle(), [""; 0]);

    console.server.borrow_mut().hangs = true;
    console.obey(console.sign_in());
    console.ask.try_send(Command::SignOut(player))?;
    assert_eq!(console.settle(), ["sign in ada"]);
    assert_eq!(console.keeper.library.achievement_account(&player)?, None);
    let changed = Report::Changed(player);
    assert_eq!(console.reports.borrow()[..], [changed.clone(), changed]);
    Ok(())
}

#[test]
fn a_conversation_that_brought_something_shortens_the_wait() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    let task = task(Account::Token {
        user: "ada".to_owned(),
        token: TOKEN.to_owned(),
    });
    for (answers, expected) in [
        (vec![], FIRST_WAIT),
        (vec![], FIRST_WAIT * 2),
        (vec![Answer::Game(list("a"))], FIRST_WAIT),
    ] {
        let end = Ok(End::Unreachable);
        let talked = Talked { answers, end };
        console.keeper.keep_answers(console.player, &task, talked);
        let wait = console.keeper.wait.map(|wait| wait.length);
        assert_eq!(wait, Some(expected));
    }
    Ok(())
}

#[test]
fn signing_out_ends_the_conversation() -> TestResult {
    let mut console = Console::signed_in(&["a"])?;
    console.unlock(&[1, 2])?;
    console.server.borrow_mut().hangs = true;
    console.ask.try_send(Command::SignOut(console.player))?;
    assert_eq!(console.settle(), ["unlock 1"]);
    let library = &console.keeper.library;
    assert_eq!(library.achievement_account(&console.player)?, None);
    Ok(())
}

#[test]
fn what_nobody_has_is_asked_for_once() -> TestResult {
    let mut console = Console::signed_in(&[])?;
    console.server.borrow_mut().lacks = Some("p1");
    console.import(&["a", "damaged"])?;
    let mut asked = console.settle();
    asked[..2].sort_unstable();
    assert_eq!(
        asked,
        [
            "identify a",
            "identify damaged",
            "list a",
            "picture p1",
            "picture p2"
        ]
    );
    console.obey(Command::Look);
    assert_eq!(console.settle(), ["identify damaged"]);
    Ok(())
}
