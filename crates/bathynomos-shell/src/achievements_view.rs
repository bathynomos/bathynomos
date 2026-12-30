//! What the view shows of the achievements (`docs/design/content.md`, "Achievements"): those of
//! all the games of a profile, the list of one of them and the account they come with.

use bathynomos_library::{Achievement, AchievementCount, AchievementState};
use cxx_qt_lib::{QList, QString, QUrl, QVariant};

use crate::achievements::picture_in;
use crate::controller::{
    QVariantMap, ShellController, count, index, map, maps, optional_index, unix_ms,
};
use crate::engines_view::SystemView;
use crate::state::{AccountState, Shell};

#[derive(Clone, Default, PartialEq)]
pub struct AchievementsView {
    pub overview: OverviewView,
    pub place: PlaceView,
    pub list: ListView,
    /// The focused achievement of the list; -1 while it is closed.
    pub list_focus: i32,
}

/// What a profile has in all its games.
#[derive(Clone, Default, PartialEq)]
pub struct OverviewView {
    /// Whether the rest is known.
    is_known: bool,
    unlocked: i32,
    total: i32,
    /// The games whose achievements are all unlocked.
    finished: i32,
    games: Vec<GameView>,
    /// The file of the picture of the profile.
    avatar: String,
    /// The name of its account; empty without one.
    account: String,
    is_refused: bool,
    is_signing_in: bool,
}

#[derive(Clone, PartialEq)]
struct GameView {
    game: i32,
    platform: SystemView,
    count: AchievementCount,
}

/// Where the achievements show, and where the page of all the games is.
#[derive(Clone, Default, PartialEq)]
pub struct PlaceView {
    /// Whether the current profile turned achievements on.
    shows: bool,
    is_open: bool,
    /// 0 for all the games, then a position among them.
    focus: i32,
    latest: Vec<(i32, AchievementView)>,
}

/// The achievements of one game.
#[derive(Clone, PartialEq)]
pub struct ListView {
    is_open: bool,
    game: i32,
    achievements: Vec<AchievementView>,
    /// Those of the game whose page is open.
    pub held: AchievementCount,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            is_open: false,
            game: -1,
            achievements: Vec::new(),
            held: AchievementCount::default(),
        }
    }
}

#[derive(Clone, PartialEq)]
struct AchievementView {
    title: String,
    description: String,
    picture: Option<String>,
    is_locked: bool,
    /// In milliseconds since the Unix epoch; 0 while it is locked, or for an unlock without a date.
    unlocked: i64,
    /// How far the player is; `target` is 0 when nothing tells.
    value: i32,
    target: i32,
}

impl AchievementView {
    fn of(achievement: &Achievement) -> Self {
        let progress = match achievement.state {
            AchievementState::Locked(progress) => progress,
            AchievementState::Unlocked(_) => None,
        };
        Self {
            title: achievement.title.clone(),
            description: achievement.description.clone(),
            picture: achievement.picture.clone(),
            is_locked: matches!(achievement.state, AchievementState::Locked(_)),
            unlocked: match achievement.state {
                AchievementState::Unlocked(Some(at)) => unix_ms(at),
                _ => 0,
            },
            value: progress.map_or(0, |progress| count(progress.value)),
            target: progress.map_or(0, |progress| count(progress.target)),
        }
    }
}

impl OverviewView {
    fn of(shell: &Shell) -> Self {
        let Some(overview) = shell.achievements_overview() else {
            return Self::default();
        };
        let counts = overview.games.iter().map(|(_, counted)| *counted);
        let finished = counts.filter(|counted| counted.unlocked == counted.total);
        let profile = shell.achievements_profile();
        // The page of a profile shows no game.
        let games = profile.map_or_else(Vec::new, |_| shell.games_with_achievements());
        let mut profiles = shell.profiles().listed();
        let profile = profiles.find(|listed| Some(listed.id) == profile);
        Self {
            is_known: true,
            unlocked: count(overview.all.unlocked),
            total: count(overview.all.total),
            finished: index(finished.count()),
            games: (games.into_iter())
                .filter_map(|(game, count)| {
                    let system = shell.library().get(game)?.system;
                    Some(GameView {
                        game: index(game),
                        platform: SystemView::of((system, shell.library().platform_name(system))),
                        count,
                    })
                })
                .collect(),
            avatar: profile
                .map(|profile| profile.avatar.clone())
                .unwrap_or_default(),
            account: (overview.account.as_ref())
                .map(|account| account.name.clone())
                .unwrap_or_default(),
            is_refused: (overview.account.as_ref()).is_some_and(|account| account.is_refused),
            is_signing_in: shell.account_state() == Some(AccountState::SigningIn),
        }
    }
}

impl PlaceView {
    fn of(shell: &Shell) -> Self {
        Self {
            shows: shell.shows_achievements(),
            is_open: shell.achievements_open(),
            focus: index(shell.achievements_row()),
            latest: (shell.latest_unlocks().into_iter())
                .map(|(game, achievement)| (index(game), AchievementView::of(achievement)))
                .collect(),
        }
    }
}

impl AchievementsView {
    pub fn of(shell: &Shell) -> Self {
        let list = shell.achievement_list();
        let options = shell.options();
        let held = options.map_or(&[][..], |options| shell.game_achievements(options.game));
        Self {
            overview: OverviewView::of(shell),
            place: PlaceView::of(shell),
            list: ListView {
                is_open: list.is_some(),
                game: optional_index(list.map(|(game, ..)| game)),
                achievements: list.map_or_else(Vec::new, |(_, achievements, _)| {
                    achievements.iter().map(AchievementView::of).collect()
                }),
                held: AchievementCount::of(held),
            },
            list_focus: optional_index(list.map(|(.., focus)| focus)),
        }
    }
}

impl ShellController {
    /// The file of the picture of this name; empty without one.
    pub(crate) fn achievement_picture(&self, name: Option<&str>) -> QUrl {
        name.map(|name| picture_in(&self.installed().achievements, name))
            .and_then(|path| Some(QUrl::from_local_file(&QString::from(path.to_str()?))))
            .unwrap_or_default()
    }

    fn achievement_entries(&self, achievement: &AchievementView) -> [(&'static str, QVariant); 7] {
        let picture = self.achievement_picture(achievement.picture.as_deref());
        [
            ("title", QVariant::from(&QString::from(&achievement.title))),
            (
                "description",
                QVariant::from(&QString::from(&achievement.description)),
            ),
            ("picture", QVariant::from(&picture)),
            ("locked", QVariant::from(&achievement.is_locked)),
            ("unlocked", QVariant::from(&achievement.unlocked)),
            ("value", QVariant::from(&achievement.value)),
            ("target", QVariant::from(&achievement.target)),
        ]
    }

    pub(crate) fn shows_achievements(&self) -> bool {
        self.achievements_view().place.shows
    }

    pub(crate) fn achievements_open(&self) -> bool {
        self.achievements_view().place.is_open
    }

    pub(crate) fn achievements_focus(&self) -> i32 {
        self.achievements_view().place.focus
    }

    pub(crate) fn latest_unlocks(&self) -> QList<QVariant> {
        let mut latest = QList::default();
        for (game, achievement) in &self.achievements_view().place.latest {
            let mut unlock = map(self.achievement_entries(achievement));
            unlock.insert(QString::from("game"), QVariant::from(game));
            latest.append(QVariant::from(&unlock));
        }
        latest
    }

    pub(crate) fn achievements_known(&self) -> bool {
        self.achievements_view().overview.is_known
    }

    pub(crate) fn achievement_counts(&self) -> QVariantMap {
        let overview = &self.achievements_view().overview;
        map([
            ("unlocked", QVariant::from(&overview.unlocked)),
            ("total", QVariant::from(&overview.total)),
            ("finished", QVariant::from(&overview.finished)),
        ])
    }

    pub(crate) fn achievement_games(&self) -> QList<QVariant> {
        let games = self.achievements_view().overview.games.iter();
        maps(games.map(|view| {
            let platform = &view.platform;
            [
                ("game", QVariant::from(&view.game)),
                ("system", QVariant::from(&platform.system.repr)),
                ("systemName", QVariant::from(&QString::from(&platform.name))),
                ("unlocked", QVariant::from(&count(view.count.unlocked))),
                ("total", QVariant::from(&count(view.count.total))),
            ]
        }))
    }

    pub(crate) fn achievements_avatar(&self) -> QString {
        QString::from(&self.achievements_view().overview.avatar)
    }

    pub(crate) fn achievements_account(&self) -> QString {
        QString::from(&self.achievements_view().overview.account)
    }

    pub(crate) fn achievements_account_refused(&self) -> bool {
        self.achievements_view().overview.is_refused
    }

    pub(crate) fn achievements_signing_in(&self) -> bool {
        self.achievements_view().overview.is_signing_in
    }

    pub(crate) fn achievement_list_open(&self) -> bool {
        self.achievements_view().list.is_open
    }

    pub(crate) fn achievement_list_game(&self) -> i32 {
        self.achievements_view().list.game
    }

    pub(crate) fn achievement_list(&self) -> QList<QVariant> {
        let achievements = self.achievements_view().list.achievements.iter();
        maps(achievements.map(|achievement| self.achievement_entries(achievement)))
    }

    pub(crate) fn achievement_focus(&self) -> i32 {
        self.achievements_view().list_focus
    }

    pub(crate) fn game_achievement_counts(&self) -> QVariantMap {
        let held = self.achievements_view().list.held;
        map([
            ("unlocked", QVariant::from(&count(held.unlocked))),
            ("total", QVariant::from(&count(held.total))),
        ])
    }
}
