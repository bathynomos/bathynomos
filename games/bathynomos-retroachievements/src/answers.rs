//! What the service answers, read as `rcheevos` does but trusted in nothing. None stands for an
//! answer that makes no sense.

use bathynomos_achievements::talk::{Achievement, SignedIn, Toward};
use serde::Deserialize;

/// The category of a finished achievement.
const FINISHED: u32 = 3;

/// From this one on, what looks like an achievement is a message of the service about the
/// client or the game.
const FIRST_MESSAGE: u32 = 101_000_001;

/// Longest name of a picture.
const NAME_LIMIT: usize = 64;

/// Achievements that the service keeps together, those of a game or some that add to them.
#[derive(PartialEq, Eq, Debug)]
pub(crate) struct Set {
    /// What to ask for the unlocks with.
    pub game: u32,
    pub achievements: Vec<Achievement>,
}

/// An account opened with a password. The service gives one name, to show and to ask with.
pub(crate) fn sign_in(body: &[u8]) -> Option<SignedIn> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Reply {
        success: bool,
        user: String,
        token: String,
    }
    let Reply {
        success,
        user,
        token,
    } = serde_json::from_slice(body).ok()?;
    (success && !user.is_empty() && !token.is_empty()).then(|| SignedIn {
        name: user.clone(),
        user,
        token,
    })
}

/// The achievements of a game, without those that are not finished and the messages.
pub(crate) fn sets(body: &[u8]) -> Option<Vec<Set>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Reply {
        success: bool,
        sets: Vec<RawSet>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct RawSet {
        game_id: u32,
        achievements: Vec<RawAchievement>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct RawAchievement {
        #[serde(rename = "ID")]
        id: u32,
        title: Option<String>,
        description: Option<String>,
        flags: u32,
        mem_addr: Option<String>,
        badge_name: Option<String>,
        #[serde(rename = "Type")]
        kind: Option<String>,
    }
    let reply: Reply = serde_json::from_slice(body).ok()?;
    reply.success.then(|| {
        reply
            .sets
            .into_iter()
            .map(|set| Set {
                game: set.game_id,
                achievements: set
                    .achievements
                    .into_iter()
                    .filter(|achievement| {
                        achievement.flags == FINISHED && achievement.id < FIRST_MESSAGE
                    })
                    .filter_map(|achievement| {
                        Some(Achievement {
                            id: achievement.id,
                            title: achievement.title.unwrap_or_default(),
                            description: achievement.description.unwrap_or_default(),
                            condition: achievement.mem_addr?,
                            picture: achievement
                                .badge_name
                                .filter(|name| is_picture(name))
                                .unwrap_or_default(),
                            toward: match achievement.kind.as_deref() {
                                Some("progression") => Some(Toward::Progression),
                                Some("win_condition") => Some(Toward::Win),
                                _ => None,
                            },
                        })
                    })
                    .collect(),
            })
            .collect()
    })
}

/// The achievements that a player unlocked in a set.
pub(crate) fn unlocks(body: &[u8]) -> Option<Vec<u32>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Reply {
        success: bool,
        user_unlocks: Vec<u32>,
    }
    let mut reply: Reply = serde_json::from_slice(body).ok()?;
    reply.user_unlocks.retain(|&id| id < FIRST_MESSAGE);
    reply.success.then_some(reply.user_unlocks)
}

/// Whether the account has `achievement`, now or from before: the service then names it.
pub(crate) fn is_unlocked(body: &[u8], achievement: u32) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Reply {
        success: bool,
        #[serde(rename = "AchievementID")]
        achievement: u32,
        error: Option<String>,
    }
    serde_json::from_slice(body).is_ok_and(|reply: Reply| {
        let had_it = reply
            .error
            .is_some_and(|error| error.starts_with("User already has"));
        reply.achievement == achievement && (reply.success || had_it)
    })
}

/// Whether `name` can name a picture, in an address and in a directory.
pub(crate) fn is_picture(name: &str) -> bool {
    (1..=NAME_LIMIT).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_has_a_name_and_a_token() {
        let read = |user: &str, token: &str| {
            sign_in(format!(r#"{{"Success":true,"User":{user},"Token":{token}}}"#).as_bytes())
        };
        assert!(read(r#""Ada""#, r#""secret""#).is_some());
        for (user, token) in [
            (r#""Ada""#, "null"),
            (r#""Ada""#, r#""""#),
            (r#""""#, r#""secret""#),
        ] {
            assert_eq!(read(user, token), None);
        }
    }

    #[test]
    fn sets_come_without_what_is_no_achievement() {
        let achievement = |id: u32, flags: u32, picture: &str| {
            format!(
                r#"{{"ID":{id},"Title":"T\u00e9","Description":null,"Flags":{flags},
                    "MemAddr":"0xH0010={id}","BadgeName":"{picture}","Points":5}}"#
            )
        };
        let set = |game: u32, achievements: &[String]| {
            format!(
                r#"{{"GameId":{game},"Type":"core","Achievements":[{}],"Leaderboards":[]}}"#,
                achievements.join(",")
            )
        };
        let body = format!(
            r#"{{"Success":true,"GameId":5,"Sets":[{},{}],"Warning":"unknown client"}}"#,
            set(
                5,
                &[
                    achievement(FIRST_MESSAGE, 3, "p"),
                    achievement(1, 3, "p1"),
                    achievement(2, 5, "p2")
                ]
            ),
            set(6, &[achievement(3, 3, "../p")]),
        );
        let expected = |id: u32, picture: &str| Achievement {
            id,
            title: "Té".to_owned(),
            description: String::new(),
            condition: format!("0xH0010={id}"),
            picture: picture.to_owned(),
            toward: None,
        };
        assert_eq!(
            sets(body.as_bytes()),
            Some(vec![
                Set {
                    game: 5,
                    achievements: vec![expected(1, "p1")]
                },
                Set {
                    game: 6,
                    achievements: vec![expected(3, "")]
                },
            ])
        );
        for end in 0..body.len() {
            assert_eq!(sets(&body.as_bytes()[..end]), None, "cut at {end}");
        }
    }

    #[test]
    fn an_answer_of_another_form_makes_no_sense() {
        let deep = "[".repeat(1 << 20);
        for body in [
            r#"{"Success":true,"Sets":[5,5,5,5]}"#,
            r#"{"Success":true,"Sets":[{"GameId":5,"Achievements":[5]}]}"#,
            r#"{"Success":false,"Sets":[]}"#,
            "{}",
            &deep,
        ] {
            assert_eq!(sets(body.as_bytes()), None);
            assert_eq!(unlocks(body.as_bytes()), None);
        }
    }

    #[test]
    fn unlocks_come_without_the_messages() {
        let read =
            |ids: &str| unlocks(format!(r#"{{"Success":true,"UserUnlocks":[{ids}]}}"#).as_bytes());
        assert_eq!(read("1,101000001,9"), Some(vec![1, 9]));
        assert_eq!(read(""), Some(vec![]));
        assert_eq!(read("-1"), None);
    }

    #[test]
    fn an_unlock_is_taken_once_the_service_names_it() {
        for (body, expected) in [
            (r#"{"Success":true,"AchievementID":7}"#, true),
            (
                r#"{"Success":false,"AchievementID":7,
                    "Error":"User already has this achievement unlocked."}"#,
                true,
            ),
            (r#"{"Success":true,"AchievementID":8}"#, false),
            (
                r#"{"Success":false,"AchievementID":7,"Error":"No."}"#,
                false,
            ),
            (r#"{"Success":true}"#, false),
            (r#"{"AchievementID":7}"#, false),
            ("{}", false),
            ("<html>", false),
        ] {
            assert_eq!(is_unlocked(body.as_bytes(), 7), expected, "{body}");
        }
    }
}
