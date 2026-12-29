//! Keeps the achievements of the current profile up to date with the service
//! ([ADR 0090](../../../docs/adr/0090-achievements.md)): sends what it unlocked, computes the
//! digests of the games, and fetches their lists and their pictures, one task at a time and
//! never while a game is in front. It has a thread of its own, on which the calls of the
//! library may take their time.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use async_channel::Receiver;
use async_io::Timer;
use bathynomos_achievements::talk::{Account, Answer, End, Task};
use bathynomos_games::{GameId, Games, ProfileId, SystemId};
use bathynomos_library::{Achievement, AchievementCount, Game, Library};
use futures_util::future::{self, Either};
use tracing::{error, info, warn};

/// Lists asked for in one conversation at most. What one brings is kept once it is over.
const LISTS: usize = 20;

/// Pictures asked for in one conversation at most.
const PICTURES: usize = 100;

/// Unlocks that show at once at most: as many are told of each game.
pub const LATEST: usize = 4;

/// How old the list of a game that was played since is when it is fetched again.
const LIST_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// How long a service that does not answer is left alone, doubled each time up to the second
/// one.
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    /// What the console does changed.
    Follow(Situation),
    /// The library holds something else: a game was added, or one was played.
    Look,
    /// What the interface shows changed: [`Report::Overview`] or [`Report::Game`] tells it, now
    /// and each time it changes.
    Show(Option<Shown>),
    /// Signs a profile in, with a password.
    SignIn(ProfileId, Account),
    /// Calls off a sign-in that goes on.
    StopSigningIn(ProfileId),
    SignOut(ProfileId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shown {
    /// What a profile has in all its games.
    Overview(ProfileId),
    /// The achievements of a game, as a profile has them.
    Game(ProfileId, GameId),
}

impl Shown {
    pub fn profile(self) -> ProfileId {
        match self {
            Self::Overview(profile) | Self::Game(profile, _) => profile,
        }
    }
}

/// What a profile has in all its games.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overview {
    /// None for a profile that is not signed in.
    pub account: Option<Signed>,
    pub all: AchievementCount,
    /// The games that have achievements, the last played first.
    pub games: Vec<(GameId, AchievementCount)>,
    /// The last [`LATEST`] unlocks of each game, the last one first.
    pub latest: Vec<(GameId, Achievement)>,
}

/// The account of a profile, as the player knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    pub name: String,
    /// The service no longer takes it as it signed in.
    pub is_refused: bool,
}

/// What decides whether there is something to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Situation {
    /// The current profile, if it turned achievements on.
    pub player: Option<ProfileId>,
    pub is_online: bool,
    /// Whether a game is in front, whose processor and network these are then.
    pub is_playing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    Overview(ProfileId, Box<Overview>),
    Game(ProfileId, GameId, Vec<Achievement>),
    /// What came of [`Command::SignIn`].
    SignedIn(ProfileId, Result<(), NotSignedIn>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotSignedIn {
    /// How the conversation ended.
    Service(End),
    /// The console could not talk to the service, or keep the account.
    Console,
}

/// What talks to the service, and reads the games.
pub trait Service: Clone {
    fn identify(
        &self,
        system: SystemId,
        content: &Path,
        directory: Option<&Path>,
        cancelled: impl Future<Output = ()>,
    ) -> impl Future<Output = bathynomos_games::Result<Option<String>>>;

    fn talk(
        &self,
        task: &Task,
        directory: &Path,
        tell: impl FnMut(Answer),
        cancelled: impl Future<Output = ()>,
    ) -> impl Future<Output = bathynomos_games::Result<End>>;
}

impl Service for Games {
    async fn identify(
        &self,
        system: SystemId,
        content: &Path,
        directory: Option<&Path>,
        cancelled: impl Future<Output = ()>,
    ) -> bathynomos_games::Result<Option<String>> {
        Self::identify(self, system, content, directory, cancelled).await
    }

    async fn talk(
        &self,
        task: &Task,
        directory: &Path,
        tell: impl FnMut(Answer),
        cancelled: impl Future<Output = ()>,
    ) -> bathynomos_games::Result<End> {
        Self::talk(self, task, directory, tell, cancelled).await
    }
}

/// One thing to do, which nothing else runs beside.
#[derive(Debug, Clone)]
enum Work {
    SignIn(ProfileId, Task),
    Talk(ProfileId, Task),
    Identify(ProfileId, Box<Game>),
}

impl Work {
    fn profile(&self) -> ProfileId {
        match self {
            Self::SignIn(profile, _) | Self::Talk(profile, _) | Self::Identify(profile, _) => {
                *profile
            }
        }
    }
}

/// What a conversation told, whatever its end.
struct Talked {
    answers: Vec<Answer>,
    end: bathynomos_games::Result<End>,
}

enum Done {
    SignIn(ProfileId, Task, Talked),
    Talk(ProfileId, Task, Talked),
    Identify(GameId, Result<Option<String>, NotIdentified>),
}

#[derive(Debug, thiserror::Error)]
enum NotIdentified {
    #[error(transparent)]
    Library(#[from] bathynomos_library::Error),
    #[error(transparent)]
    Games(#[from] bathynomos_games::Error),
}

/// While the service is left alone.
#[derive(Clone, Copy)]
struct Wait {
    until: Instant,
    length: Duration,
}

impl Wait {
    fn is_over(&self) -> bool {
        self.until <= Instant::now()
    }
}

struct Keeper<S, R> {
    library: Arc<Library>,
    service: S,
    /// Where the pictures are, as `<name>.png`.
    pictures: PathBuf,
    report: R,
    situation: Situation,
    shown: Option<Shown>,
    /// What the player waits for.
    signing_in: Option<(ProfileId, Account)>,
    wait: Option<Wait>,
    /// The games whose digest could not be looked for, until the library changes.
    unread: HashSet<GameId>,
    /// The pictures that the service does not have.
    absent: HashSet<String>,
}

/// Starts the keeper, which ends once `commands` closes.
pub fn start(
    library: Arc<Library>,
    service: impl Service + Send + 'static,
    pictures: PathBuf,
    commands: Receiver<Command>,
    report: impl Fn(Report) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("achievements".into())
        .spawn(move || {
            if let Err(error) = fs::create_dir_all(&pictures) {
                error!(%error, "the achievements have no pictures");
            }
            let keeper = Keeper::new(library, service, pictures, report);
            async_io::block_on(keeper.serve(&commands));
        })
}

/// Does `work` until it is `cancelled`.
async fn run(
    service: impl Service,
    pictures: PathBuf,
    work: Work,
    cancelled: impl Future<Output = ()>,
) -> Done {
    let talk = async |task: &Task, cancelled| {
        let mut answers = Vec::new();
        let end = service
            .talk(task, &pictures, |answer| answers.push(answer), cancelled)
            .await;
        Talked { answers, end }
    };
    match work {
        Work::SignIn(profile, task) => {
            let talked = talk(&task, cancelled).await;
            Done::SignIn(profile, task, talked)
        }
        Work::Talk(profile, task) => {
            let talked = talk(&task, cancelled).await;
            Done::Talk(profile, task, talked)
        }
        Work::Identify(_, game) => {
            let identify = async {
                let files = game.reachable_files()?;
                let directory = files.content_dir.as_deref();
                let digest = service
                    .identify(game.system, &files.content, directory, cancelled)
                    .await?;
                Ok(digest)
            };
            Done::Identify(game.id, identify.await)
        }
    }
}

/// Where the picture of this name is.
pub fn picture_in(pictures: &Path, name: &str) -> PathBuf {
    pictures.join(format!("{name}.png"))
}

/// An achievement shows its picture once the console has it in `pictures`.
pub fn check_picture(pictures: &Path, achievement: &mut Achievement) {
    let is_absent = |name: &mut String| !picture_in(pictures, name).exists();
    achievement.picture.take_if(is_absent);
}

/// With nothing to do yet.
fn task(account: Account) -> Task {
    Task {
        account,
        unlocks: Vec::new(),
        games: Vec::new(),
        pictures: Vec::new(),
    }
}

impl<S: Service, R: Fn(Report)> Keeper<S, R> {
    fn new(library: Arc<Library>, service: S, pictures: PathBuf, report: R) -> Self {
        Self {
            library,
            service,
            pictures,
            report,
            situation: Situation::default(),
            shown: None,
            signing_in: None,
            wait: None,
            unread: HashSet::new(),
            absent: HashSet::new(),
        }
    }

    async fn serve(mut self, commands: &Receiver<Command>) {
        loop {
            while let Ok(command) = commands.try_recv() {
                self.obey(command);
            }
            if commands.is_closed() {
                return;
            }
            // Read before the work is looked for, which its end in between would escape.
            let wait = self.wait.filter(|wait| !wait.is_over());
            match self.next_work() {
                Some(work) => self.work(work, commands).await,
                None => {
                    let again = async {
                        match wait {
                            Some(wait) => Timer::at(wait.until).await,
                            None => future::pending().await,
                        };
                    };
                    let woken = match future::select(pin!(commands.recv()), pin!(again)).await {
                        Either::Left((command, _)) => command.ok(),
                        Either::Right(_) => None,
                    };
                    if let Some(command) = woken {
                        self.obey(command);
                    }
                }
            }
        }
    }

    /// Does `work`, unless a command calls it off meanwhile, and keeps what comes of it.
    async fn work(&mut self, work: Work, commands: &Receiver<Command>) {
        let (cancel, cancelled) = async_channel::bounded::<()>(1);
        let cancelled = async move {
            let _ = cancelled.recv().await;
        };
        let running = run(
            self.service.clone(),
            self.pictures.clone(),
            work.clone(),
            cancelled,
        );
        let mut running = pin!(running);
        let done = loop {
            match future::select(running.as_mut(), pin!(commands.recv())).await {
                Either::Left((done, _)) => break done,
                Either::Right((Ok(command), _)) => {
                    let signs_out =
                        matches!(command, Command::SignOut(profile) if profile == work.profile());
                    self.obey(command);
                    if signs_out || !self.allows(&work) {
                        cancel.close();
                    }
                }
                Either::Right((Err(_), _)) => {
                    cancel.close();
                    break running.await;
                }
            }
        };
        self.keep(done);
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Follow(situation) => {
                let is_back = situation.is_online && !self.situation.is_online;
                // The wait of another player may be about their account.
                if is_back || situation.player != self.situation.player {
                    self.wait = None;
                }
                self.situation = situation;
            }
            Command::Look => {
                self.unread.clear();
                if let Some(shown) = self.shown {
                    self.tell(shown.profile());
                }
            }
            Command::Show(shown) => {
                self.shown = shown;
                if let Some(shown) = shown {
                    self.tell(shown.profile());
                }
            }
            Command::SignIn(profile, account) => self.signing_in = Some((profile, account)),
            Command::StopSigningIn(profile) => {
                self.signing_in.take_if(|(asked, _)| *asked == profile);
            }
            Command::SignOut(profile) => {
                self.signing_in.take_if(|(asked, _)| *asked == profile);
                match self.library.sign_out_achievements(&profile) {
                    Ok(_) => self.tell(profile),
                    Err(error) => error!(%profile, %error, "cannot sign a profile out"),
                }
            }
        }
    }

    /// Tells what shows, if it is about `profile`.
    fn tell(&self, profile: ProfileId) {
        let Some(shown) = self.shown.filter(|shown| shown.profile() == profile) else {
            return;
        };
        let report = match shown {
            Shown::Overview(_) => self
                .overview(&profile)
                .map(|overview| Report::Overview(profile, Box::new(overview))),
            Shown::Game(_, game) => {
                self.library
                    .achievements(&profile, &game)
                    .map(|mut achievements| {
                        achievements
                            .iter_mut()
                            .for_each(|it| check_picture(&self.pictures, it));
                        Report::Game(profile, game, achievements)
                    })
            }
        };
        match report {
            Ok(report) => (self.report)(report),
            Err(error) => error!(%profile, %error, "cannot read the achievements of a profile"),
        }
    }

    fn overview(&self, profile: &ProfileId) -> Result<Overview, bathynomos_library::Error> {
        let account = self.library.achievement_account(profile)?;
        let mut latest = self.library.latest_unlocks(profile, LATEST)?;
        for (_, achievement) in &mut latest {
            check_picture(&self.pictures, achievement);
        }
        Ok(Overview {
            account: account.map(|account| Signed {
                name: account.name,
                is_refused: account.access.is_none(),
            }),
            all: self.library.profile_achievement_count(profile)?,
            games: self.library.achievement_counts(profile)?,
            latest,
        })
    }

    /// Whether `work` may go on.
    fn allows(&self, work: &Work) -> bool {
        let serves = |profile| {
            self.signing_in.is_none()
                && self.situation.player == Some(profile)
                && !self.situation.is_playing
        };
        match work {
            Work::SignIn(profile, task) => self
                .signing_in
                .as_ref()
                .is_some_and(|(asked, account)| asked == profile && *account == task.account),
            Work::Talk(profile, _) => serves(*profile) && self.situation.is_online,
            Work::Identify(profile, _) => serves(*profile),
        }
    }

    fn next_work(&mut self) -> Option<Work> {
        if let Some((profile, account)) = &self.signing_in {
            return Some(Work::SignIn(*profile, task(account.clone())));
        }
        let profile = self
            .situation
            .player
            .filter(|_| !self.situation.is_playing)?;
        self.work_of(profile).unwrap_or_else(|error| {
            error!(%profile, %error, "cannot tell what the achievements lack");
            None
        })
    }

    /// Unlocks come first, then lists once there are enough for a conversation or no other can
    /// come, then pictures.
    fn work_of(&mut self, profile: ProfileId) -> Result<Option<Work>, bathynomos_library::Error> {
        let account = self.library.achievement_account(&profile)?;
        let Some(access) = account.and_then(|account| account.access) else {
            return Ok(None);
        };
        let may_talk = self.situation.is_online && self.wait.is_none_or(|wait| wait.is_over());
        let unlocks = self.library.unlocks_to_send(&profile)?;
        let mut games =
            self.library
                .achievement_lists_to_fetch(&profile, SystemTime::now(), LIST_AGE)?;
        let unidentified = self
            .library
            .games_without_achievement_digest()?
            .into_iter()
            .find(|game| !self.unread.contains(&game.id));
        let is_enough = !unlocks.is_empty()
            || games.len() >= LISTS
            || (unidentified.is_none() && !games.is_empty());
        if may_talk && is_enough {
            games.truncate(LISTS);
            return Ok(Some(Work::Talk(
                profile,
                Task {
                    unlocks,
                    games,
                    ..task(access)
                },
            )));
        }
        if let Some(game) = unidentified {
            return Ok(Some(Work::Identify(profile, Box::new(game))));
        }
        if !may_talk {
            return Ok(None);
        }
        let mut pictures = self
            .library
            .missing_achievement_pictures(&profile, &self.pictures)?;
        pictures.retain(|name| !self.absent.contains(name));
        pictures.truncate(PICTURES);
        Ok((!pictures.is_empty()).then(|| {
            Work::Talk(
                profile,
                Task {
                    pictures,
                    ..task(access)
                },
            )
        }))
    }

    fn keep(&mut self, done: Done) {
        match done {
            Done::SignIn(profile, task, talked) => {
                let asked = (profile, task.account);
                // Otherwise the player signed out, or tries again.
                if self.signing_in.as_ref() == Some(&asked) {
                    self.signing_in = None;
                    let signed_in = self.sign_in(profile, talked);
                    self.tell(profile);
                    (self.report)(Report::SignedIn(profile, signed_in));
                }
            }
            Done::Talk(profile, task, talked) => self.keep_answers(profile, &task, talked),
            Done::Identify(game, identified) => self.keep_digest(game, identified),
        }
    }

    fn sign_in(&mut self, profile: ProfileId, talked: Talked) -> Result<(), NotSignedIn> {
        let end = talked.end.map_err(|error| {
            error!(%profile, %error, "cannot sign a profile in");
            NotSignedIn::Console
        })?;
        let signed_in = talked.answers.into_iter().find_map(|answer| match answer {
            Answer::SignedIn(account) => Some(account),
            _ => None,
        });
        let account = signed_in
            .filter(|_| end == End::Done)
            .ok_or(NotSignedIn::Service(end))?;
        match self.library.sign_in_achievements(&profile, &account) {
            Ok(true) => {
                self.wait = None;
                info!(%profile, "signed in to the service of achievements");
                Ok(())
            }
            Ok(false) => Err(NotSignedIn::Console),
            Err(error) => {
                error!(%profile, %error, "cannot keep the account of a profile");
                Err(NotSignedIn::Console)
            }
        }
    }

    fn keep_answers(&mut self, profile: ProfileId, task: &Task, talked: Talked) {
        let Account::Token { user, .. } = &task.account else {
            return;
        };
        let mut asked: HashSet<&str> = task.pictures.iter().map(String::as_str).collect();
        let answered = talked.answers.len();
        let count = |is: fn(&Answer) -> bool| talked.answers.iter().filter(|it| is(it)).count();
        for answer in &talked.answers {
            let kept = match answer {
                Answer::Sent {
                    achievement,
                    accepted,
                } => {
                    if !accepted {
                        warn!(achievement, "the service does not take an unlock");
                    }
                    self.library.unlock_sent(&profile, user, *achievement)
                }
                Answer::Game(game) => self
                    .library
                    .store_achievements(&profile, user, game, SystemTime::now())
                    .map(|_| ()),
                Answer::Picture(name) => {
                    asked.remove(name.as_str());
                    Ok(())
                }
                Answer::SignedIn(_) | Answer::End(_) => Ok(()),
            };
            if let Err(error) = kept {
                error!(%profile, %error, "cannot keep what the service answered");
                self.leave_alone(LONGEST_WAIT);
                return;
            }
        }
        if answered > 0 {
            self.wait = None;
        }
        match talked.end {
            Ok(End::Done) => {
                self.wait = None;
                info!(
                    unlocks = count(|it| matches!(it, Answer::Sent { accepted: true, .. })),
                    games = count(
                        |it| matches!(it, Answer::Game(game) if !game.achievements.is_empty())
                    ),
                    pictures = count(|it| matches!(it, Answer::Picture(_))),
                    "the service of achievements answered"
                );
                self.absent.extend(asked.into_iter().map(str::to_owned));
                if answered < task.unlocks.len() + task.games.len() {
                    warn!("the service did not answer everything");
                    self.leave_alone(FIRST_WAIT);
                }
            }
            Ok(End::Refused) => {
                info!(%profile, "the service no longer takes the account of a profile");
                if let Err(error) = self
                    .library
                    .refuse_achievement_access(&profile, &task.account)
                {
                    error!(%profile, %error, "cannot forget an account that is refused");
                    self.leave_alone(LONGEST_WAIT);
                }
            }
            Ok(end @ (End::Unreachable | End::Busy)) => {
                info!(?end, "the service is left alone for a while");
                self.leave_alone(FIRST_WAIT);
            }
            Ok(end @ (End::Unconfirmed | End::Outdated)) => {
                warn!(?end, "the service does not serve this console");
                self.leave_alone(LONGEST_WAIT);
            }
            Err(bathynomos_games::Error::Cancelled) => {}
            Err(error) => {
                error!(%error, "cannot talk to the service of achievements");
                self.leave_alone(FIRST_WAIT);
            }
        }
        self.tell(profile);
    }

    /// Asks nothing of the service for twice as long as the last time, and for `at_least`.
    fn leave_alone(&mut self, at_least: Duration) {
        let length = self
            .wait
            .map_or(at_least, |wait| (wait.length * 2).max(at_least))
            .min(LONGEST_WAIT);
        self.wait = Some(Wait {
            until: Instant::now() + length,
            length,
        });
    }

    fn keep_digest(&mut self, game: GameId, identified: Result<Option<String>, NotIdentified>) {
        let kept = match identified {
            Err(NotIdentified::Games(bathynomos_games::Error::Cancelled)) => return,
            Err(error) => Err(error),
            Ok(digest) => self
                .library
                .set_achievement_digest(&game, digest.as_deref())
                .map_err(NotIdentified::from),
        };
        if let Err(error) = kept {
            error!(%game, %error, "cannot tell the service which game it is");
            self.unread.insert(game);
        }
    }
}

#[cfg(test)]
mod tests;
