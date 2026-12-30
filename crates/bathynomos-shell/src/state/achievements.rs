//! The achievements that the interface shows ([ADR 0090](../../../../docs/adr/0090-achievements.md)):
//! the account of a profile on its page, the page of all the games, the list of a game and the
//! notices. Nothing shows for a profile that did not turn them on.

use std::mem;

use bathynomos_achievements::talk::Account;
use bathynomos_design::text_entry::{Charset, Kind, Limit, Request};
use bathynomos_games::{GameId, ProfileId};
use bathynomos_library::{Achievement, AchievementCount, AchievementState};

use super::add::vertical;
use super::options::{GamePage, Options};
use super::{
    Accepts, Act, Direction, Effect, MenuOver, Milestone, NoticeKind, ProfileRow, ProfilesPlace,
    Screen, Shell, Subject, SystemButton, TextSubject,
};
use crate::achievements::{Command, LATEST, Overview, Report, Shown, Situation};
use crate::profiles;

/// Longest name and password typed for an account, in characters.
const ACCOUNT_LIMIT: usize = 255;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Achievements {
    /// What was last asked for.
    shown: Option<Shown>,
    /// What was last told.
    situation: Situation,
    overview: Option<(ProfileId, Overview)>,
    list: Option<(ProfileId, GameId, Vec<Achievement>)>,
    /// The name typed for the account of a profile, until it is signed in.
    user: Option<(ProfileId, String)>,
    /// The profile whose account the service is asked about.
    signing_in: Option<ProfileId>,
    page: Option<AchievementsPage>,
    /// Whether the list of a game is open, with something in it.
    lists: bool,
    /// How many unlocks were told, which tells their notices apart.
    told: u32,
}

/// The page of all the games of a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AchievementsPage {
    profile: ProfileId,
    /// Whether it opened from the page of the profile, which B goes back to, or from home.
    is_from_profile: bool,
    /// None for all of them.
    game: Option<GameId>,
    /// The focused achievement of that game, once its list is open.
    list: Option<usize>,
}

/// An unlock that a notice tells.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Unlock {
    pub title: String,
    pub picture: Option<String>,
}

/// What A does on the page of all the games.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AchievementsAccept {
    List(GameId),
    /// Opens the page of the profile on the row that signs in.
    AddAccount,
}

/// What the page of a profile says of its account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccountState {
    #[default]
    None,
    SigningIn,
    SignedIn,
    /// The service no longer takes it as it signed in.
    Refused,
}

impl Shell {
    /// Whether the current profile turned achievements on.
    pub fn shows_achievements(&self) -> bool {
        let current = self.profiles.current();
        current.is_some_and(|current| self.profile_shows_achievements(current))
    }

    /// The buttons under the recent row.
    pub(super) fn system_row(&self) -> Vec<SystemButton> {
        SystemButton::row(self.shows_achievements())
    }

    pub(super) fn profile_shows_achievements(&self, id: ProfileId) -> bool {
        (self.profiles.listed()).any(|profile| profile.id == id && profile.shows_achievements)
    }

    /// Whether the page of all the games shows, or the list of one of them over it, under quick
    /// access or not.
    pub fn achievements_open(&self) -> bool {
        matches!(
            self.screen,
            Screen::Achievements
                | Screen::QuickAccess {
                    over: MenuOver::Achievements,
                    ..
                }
        )
    }

    fn achievements_page(&self) -> Option<AchievementsPage> {
        (self.achievements.page).filter(|_| self.achievements_open())
    }

    /// The profile whose achievements show on the page of all the games.
    pub fn achievements_profile(&self) -> Option<ProfileId> {
        self.achievements_page().map(|page| page.profile)
    }

    /// The profile whose page is open, if it turned achievements on.
    fn profile_with_achievements(&self) -> Option<ProfileId> {
        let is_open = self.profiles_open() && self.profiles.place() == ProfilesPlace::Page;
        let focused = self.profiles.focused().filter(|_| is_open)?;
        focused.shows_achievements.then_some(focused.id)
    }

    /// What a profile has in all its games; none until it is known.
    fn overview_of(&self, profile: ProfileId) -> Option<&Overview> {
        let (of, overview) = self.achievements.overview.as_ref()?;
        (*of == profile).then_some(overview)
    }

    /// What the page of a profile or that of all the games shows.
    pub fn achievements_overview(&self) -> Option<&Overview> {
        let profile = self
            .achievements_profile()
            .or_else(|| self.profile_with_achievements())?;
        self.overview_of(profile)
    }

    /// Whether the page of all the games has something to list; none until it is known.
    pub fn has_achievements(&self) -> Option<bool> {
        self.achievements_overview().map(|overview| {
            let mut games = overview.games.iter();
            games.any(|(game, _)| self.library.position(game).is_some())
        })
    }

    /// The account of the profile whose page is open; none until it is known.
    pub fn account_state(&self) -> Option<AccountState> {
        let profile = self.profile_with_achievements()?;
        if self.achievements.signing_in == Some(profile) {
            return Some(AccountState::SigningIn);
        }
        Some(match &self.overview_of(profile)?.account {
            None => AccountState::None,
            Some(account) if account.is_refused => AccountState::Refused,
            Some(_) => AccountState::SignedIn,
        })
    }

    /// The rows about achievements of the page of a profile that turned them on.
    pub(super) fn achievement_rows(&self) -> Vec<ProfileRow> {
        if self.profile_with_achievements().is_none() {
            return Vec::new();
        }
        let account: &[_] = match self.account_state() {
            None => &[],
            Some(AccountState::None) => &[ProfileRow::SignIn],
            Some(AccountState::SignedIn) => &[ProfileRow::SignOut],
            Some(AccountState::SigningIn | AccountState::Refused) => {
                let is_signed = self.achievements_overview().map(|it| it.account.is_some());
                if is_signed == Some(true) {
                    &[ProfileRow::SignIn, ProfileRow::SignOut]
                } else {
                    &[ProfileRow::SignIn]
                }
            }
        };
        let first = [ProfileRow::AllAchievements];
        first.iter().chain(account).copied().collect()
    }

    /// The games of the page, by their places in the library, the last played first.
    pub fn games_with_achievements(&self) -> Vec<(usize, AchievementCount)> {
        let Some(overview) = self.achievements_overview() else {
            return Vec::new();
        };
        let positions = self.library.positions();
        let games = overview.games.iter();
        games
            .filter_map(|(game, count)| Some((*positions.get(game)?, *count)))
            .collect()
    }

    /// The focused row of the page: 0 for all the games, then those of
    /// [`Shell::games_with_achievements`].
    pub fn achievements_row(&self) -> usize {
        let focused = self.focused_game_with_achievements();
        let mut games = self.games_with_achievements().into_iter();
        focused
            .and_then(|focused| games.position(|(game, _)| game == focused))
            .map_or(0, |place| place + 1)
    }

    /// The focused game of the page; none for all of them.
    fn focused_game_with_achievements(&self) -> Option<usize> {
        let game = self.achievements_page()?.game?;
        self.library.position(&game)
    }

    /// Whether the page of all the games has a row for `game`. Once its list is open, it goes
    /// when that list turns out empty.
    fn lists_achievements_of(&self, game: GameId) -> bool {
        let is_empty = matches!(&self.achievements.list, Some((_, of, list)) if *of == game && list.is_empty());
        let counted = self.achievements_overview().map(|it| &it.games);
        !is_empty
            && self.library.position(&game).is_some()
            && counted.is_none_or(|games| games.iter().any(|(counted, _)| *counted == game))
    }

    /// The last unlocks in the focused game, or in all of them, an achievement that several
    /// games share told once.
    pub fn latest_unlocks(&self) -> Vec<(usize, &Achievement)> {
        let (Some(page), Some(overview)) = (self.achievements_page(), self.achievements_overview())
        else {
            return Vec::new();
        };
        let mut latest: Vec<(usize, &Achievement)> = Vec::new();
        for (game, achievement) in &overview.latest {
            let is_told = latest.iter().any(|(_, told)| {
                (&told.source, &told.id) == (&achievement.source, &achievement.id)
            });
            if page.game.is_some_and(|focused| focused != *game) || is_told {
                continue;
            }
            if let Some(position) = self.library.position(game) {
                latest.push((position, achievement));
            }
            if latest.len() == LATEST {
                break;
            }
        }
        latest
    }

    /// The achievements of a game for the player whose list shows; empty until they are known.
    fn achievements_of(&self, profile: ProfileId, game: GameId) -> &[Achievement] {
        match &self.achievements.list {
            Some((of, about, list)) if (*of, *about) == (profile, game) => list,
            _ => &[],
        }
    }

    /// The achievements of `game` for the current player; empty while they are off.
    pub fn game_achievements(&self, game: usize) -> &[Achievement] {
        let id = self.library.get(game).map(|game| game.id);
        match self.profiles.current().zip(id) {
            Some((profile, game)) if self.shows_achievements() => {
                self.achievements_of(profile, game)
            }
            _ => &[],
        }
    }

    /// The list open over the page of a game or that of all of them: the game, its
    /// achievements and the focused one.
    pub fn achievement_list(&self) -> Option<(usize, &[Achievement], usize)> {
        if let Some(options) = self.options() {
            let Some(GamePage::Achievements(focus)) = options.page else {
                return None;
            };
            return Some((options.game, self.game_achievements(options.game), focus));
        }
        let page = self.achievements_page()?;
        let (game, focus) = page.game.zip(page.list)?;
        let achievements = self.achievements_of(page.profile, game);
        Some((self.library.position(&game)?, achievements, focus))
    }

    /// Tells what the keeper of the achievements works for, and asks for what shows.
    pub(super) fn follow_achievements(&mut self, library_changed: bool) -> Vec<Effect> {
        let player = self
            .profiles
            .current()
            .filter(|_| self.shows_achievements());
        let situation = player.map_or(Situation::default(), |player| Situation {
            player: Some(player),
            is_online: self.connected(),
            is_playing: self.screen.shows_the_game() || self.current_launch().is_some(),
        });
        let shown = self.achievements_to_show();
        let mut effects = Vec::new();
        let is_on = |profile: &ProfileId| self.profile_shows_achievements(*profile);
        let stopped = self.achievements.signing_in.filter(|it| !is_on(it));
        let keeps_user = self
            .achievements
            .user
            .as_ref()
            .is_some_and(|(of, _)| is_on(of));
        let achievements = &mut self.achievements;
        if !keeps_user {
            achievements.user = None;
        }
        if let Some(profile) = stopped {
            achievements.signing_in = None;
            effects.push(Effect::Achievements(Command::StopSigningIn(profile)));
        }
        if situation != achievements.situation {
            achievements.situation = situation;
            effects.push(Effect::Achievements(Command::Follow(situation)));
        }
        if shown != achievements.shown {
            achievements.shown = shown;
            let profile = shown.map(Shown::profile);
            achievements
                .overview
                .take_if(|(of, _)| Some(*of) != profile);
            achievements
                .list
                .take_if(|(of, game, _)| shown != Some(Shown::Game(*of, *game)));
            effects.push(Effect::Achievements(Command::Show(shown)));
        } else if library_changed && (situation.player.is_some() || shown.is_some()) {
            effects.push(Effect::Achievements(Command::Look));
        }
        let listed = self
            .achievement_list()
            .map(|(_, list, _)| list)
            .filter(|list| !list.is_empty())
            .map(|list| Milestone::AchievementsShown {
                unlocked: (list.iter())
                    .filter(|it| matches!(it.state, AchievementState::Unlocked(_)))
                    .count(),
                total: list.len(),
            });
        let was_listed = mem::replace(&mut self.achievements.lists, listed.is_some());
        effects.extend(listed.filter(|_| !was_listed).map(Effect::Milestone));
        effects
    }

    fn achievements_to_show(&self) -> Option<Shown> {
        if let Some(page) = self.achievements_page() {
            let list = page.game.filter(|_| page.list.is_some());
            return Some(list.map_or(Shown::Overview(page.profile), |game| {
                Shown::Game(page.profile, game)
            }));
        }
        if let Some(profile) = self.profile_with_achievements() {
            return Some(Shown::Overview(profile));
        }
        let options = self.options().filter(|_| self.shows_achievements())?;
        let game = self.library.get(options.game)?.id;
        Some(Shown::Game(self.profiles.current()?, game))
    }

    /// What was focused or open and went gives way to what is left.
    pub(super) fn settle_achievements(&mut self) {
        if !self.shows_achievements() {
            self.home.leave_achievements_button();
        }
        if let Some(options) = self.options()
            && let Some(GamePage::Achievements(focus)) = options.page
        {
            let last = self.game_achievements(options.game).len().checked_sub(1);
            if let Some(options) = self.options_mut() {
                options.page = last.map(|last| GamePage::Achievements(focus.min(last)));
            }
        }
        if !self.achievements_open() {
            self.achievements.page = None;
            return;
        }
        let page = self.achievements.page;
        let Some(mut page) = page.filter(|page| self.profile_shows_achievements(page.profile))
        else {
            self.leave_achievements(Screen::HOME);
            return;
        };
        if page
            .game
            .is_some_and(|game| !self.lists_achievements_of(game))
        {
            (page.game, page.list) = (None, None);
        }
        if let (Some(game), Some(focus)) = (page.game, page.list) {
            let last = self.achievements_of(page.profile, game).len();
            page.list = Some(focus.min(last.saturating_sub(1)));
        }
        self.achievements.page = Some(page);
    }

    /// Shows `screen` in the place of the page, under quick access if it is open.
    fn leave_achievements(&mut self, screen: Screen) {
        self.achievements.page = None;
        self.screen = match self.screen {
            Screen::QuickAccess { dialog, .. } => Screen::QuickAccess {
                over: MenuOver::HOME,
                dialog,
            },
            _ => screen,
        };
    }

    pub(super) fn open_achievements(&mut self, profile: ProfileId, is_from_profile: bool) {
        self.achievements.page = Some(AchievementsPage {
            profile,
            is_from_profile,
            game: None,
            list: None,
        });
        self.screen = Screen::Achievements;
    }

    pub(super) fn achievements_accept(&self) -> Option<AchievementsAccept> {
        let page = self.achievements_page()?;
        if self.has_achievements() == Some(false) {
            let overview = self.achievements_overview()?;
            return overview
                .account
                .is_none()
                .then_some(AchievementsAccept::AddAccount);
        }
        page.game
            .filter(|_| page.list.is_none())
            .map(AchievementsAccept::List)
    }

    pub(super) fn achievements_accepts(&self) -> Accepts {
        self.achievements_accept()
            .map_or(Accepts::Nothing, Accepts::Achievements)
    }

    /// The page of all the games, or the list of one of them.
    pub(super) fn act_achievements(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        let Some(mut page) = self.achievements_page() else {
            return Vec::new();
        };
        match action {
            Act::Back if page.list.is_some() => page.list = None,
            Act::Back => {
                self.leave_achievements(if page.is_from_profile {
                    Screen::Profiles { dialog: None }
                } else {
                    Screen::HOME
                });
                return Vec::new();
            }
            Act::Accept => match self.achievements_accept() {
                Some(AchievementsAccept::List(_)) => page.list = Some(0),
                Some(AchievementsAccept::AddAccount) => {
                    self.leave_achievements(Screen::Profiles { dialog: None });
                    self.profiles.open_page(page.profile, ProfileRow::SignIn);
                    return Vec::new();
                }
                None => return Vec::new(),
            },
            Act::Move(direction) => {
                let moved = if let (Some(game), Some(focus)) = (page.game, page.list) {
                    let count = self.achievements_of(page.profile, game).len();
                    let next = next_row(focus, count, direction);
                    next.inspect(|&next| page.list = Some(next)).is_some()
                } else {
                    let games = self.games_with_achievements().into_iter();
                    let games = games.filter_map(|(game, _)| Some(self.library.get(game)?.id));
                    let rows: Vec<_> = [None].into_iter().chain(games.map(Some)).collect();
                    let next = vertical(&rows, page.game, direction);
                    next.inspect(|&next| page.game = next).is_some()
                };
                if !moved {
                    return self.boundary(Some(direction), repeat);
                }
            }
        }
        self.achievements.page = Some(page);
        Vec::new()
    }

    /// The list of a game over its page.
    pub(super) fn act_game_achievements(
        &mut self,
        mut options: Options,
        focus: usize,
        action: Act,
        repeat: bool,
    ) -> Vec<Effect> {
        match action {
            Act::Back => options.page = None,
            Act::Accept => return Vec::new(),
            Act::Move(direction) => {
                let count = self.game_achievements(options.game).len();
                let Some(next) = next_row(focus, count, direction) else {
                    return self.boundary(Some(direction), repeat);
                };
                options.page = Some(GamePage::Achievements(next));
            }
        }
        self.screen = Screen::home(Some(options));
        Vec::new()
    }

    /// The switch on the page of a profile.
    pub(super) fn switch_achievements(&mut self) -> Vec<Effect> {
        let focused = self.profiles.focused();
        let request = focused.map(|profile| profiles::Request::ShowAchievements {
            profile: profile.id,
            shown: !profile.shows_achievements,
        });
        request.map(Effect::Profile).into_iter().collect()
    }

    /// Asks for the name of an account, then for its password.
    pub(super) fn sign_in_to_achievements(&mut self) -> Vec<Effect> {
        if self.account_state() == Some(AccountState::SigningIn) {
            return self.boundary(None, false);
        }
        let Some(profile) = self.profile_with_achievements() else {
            return Vec::new();
        };
        let typed = self.achievements.user.clone();
        let account = || self.overview_of(profile)?.account.as_ref();
        let request = Request {
            text: (typed.filter(|(of, _)| *of == profile))
                .map(|(_, user)| user)
                .or_else(|| account().map(|account| account.name.clone()))
                .unwrap_or_default(),
            kind: Kind::Text,
            min_chars: 1,
            max: Limit::Chars(ACCOUNT_LIMIT),
            charset: Charset::Any,
        };
        self.ask_text(TextSubject::AccountName, request, |shell, user| {
            let Some(typed) = shell.profile_with_achievements().zip(user) else {
                return Vec::new();
            };
            shell.achievements.user = Some(typed);
            let request = Request {
                text: String::new(),
                kind: Kind::Password,
                min_chars: 1,
                max: Limit::Chars(ACCOUNT_LIMIT),
                charset: Charset::Any,
            };
            shell.ask_text(TextSubject::AccountPassword, request, Self::password_typed);
            Vec::new()
        });
        Vec::new()
    }

    fn password_typed(&mut self, password: Option<String>) -> Vec<Effect> {
        let typed = self.achievements.user.clone();
        let Some((password, (profile, user))) = password.zip(typed) else {
            return Vec::new();
        };
        self.achievements.signing_in = Some(profile);
        let account = Account::Password { user, password };
        vec![Effect::Achievements(Command::SignIn(profile, account))]
    }

    /// Nothing is lost: what the profile unlocked waits for the same account.
    pub(super) fn sign_out_of_achievements(&mut self) -> Vec<Effect> {
        let Some(profile) = self.profile_with_achievements() else {
            return Vec::new();
        };
        self.achievements.signing_in.take_if(|it| *it == profile);
        vec![Effect::Achievements(Command::SignOut(profile))]
    }

    pub(super) fn achievements_reported(&mut self, report: Report) {
        match report {
            Report::Overview(profile, overview) => {
                if self.achievements.shown == Some(Shown::Overview(profile)) {
                    self.achievements.overview = Some((profile, *overview));
                }
            }
            Report::Game(profile, game, list) => {
                if self.achievements.shown == Some(Shown::Game(profile, game)) {
                    self.achievements.list = Some((profile, game, list));
                }
            }
            Report::SignedIn(profile, signed_in) => {
                let is_awaited = self.achievements.signing_in.take_if(|it| *it == profile);
                match signed_in {
                    Ok(()) => {
                        self.achievements.user.take_if(|(of, _)| *of == profile);
                    }
                    Err(why)
                        if is_awaited.is_some() && self.profile_shows_achievements(profile) =>
                    {
                        self.notify(NoticeKind::NotSignedIn(why), Subject::Profiles);
                    }
                    Err(_) => {}
                }
            }
        }
    }

    /// The open game had its player unlock these, by the order in which they were.
    pub(super) fn achievements_unlocked(&mut self, unlocked: Vec<Achievement>) -> Vec<Effect> {
        if !self.shows_achievements() {
            return Vec::new();
        }
        let told = vec![Effect::Milestone(Milestone::AchievementTold); unlocked.len()];
        for achievement in unlocked {
            self.achievements.told = self.achievements.told.wrapping_add(1);
            self.notify(
                NoticeKind::AchievementUnlocked(Unlock {
                    title: achievement.title,
                    picture: achievement.picture,
                }),
                Subject::Achievement(self.achievements.told),
            );
        }
        told
    }
}

/// The row after `focus` in `direction`, in a list of `count`.
fn next_row(focus: usize, count: usize, direction: Direction) -> Option<usize> {
    match direction {
        Direction::Up => focus.checked_sub(1),
        Direction::Down => Some(focus + 1).filter(|&next| next < count),
        Direction::Left | Direction::Right => None,
    }
}
