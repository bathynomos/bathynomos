//! The requests that RetroAchievements takes, in its casual mode, and what it answers.
//! Nothing here opens a connection.

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::fmt;
use std::mem::MaybeUninit;
use std::ptr;
use std::slice;

const OK: c_int = 0;
/// `RC_ACHIEVEMENT_CATEGORY_CORE`: a finished achievement.
const FINISHED: u32 = 3;
/// `RC_IMAGE_TYPE_ACHIEVEMENT`
const PICTURE_OF_ACHIEVEMENT: u32 = 2;
/// `RC_CLIENT_ACHIEVEMENT_WARNING_ID`: from this one on, what looks like an achievement is a
/// message of the service about the client.
const FIRST_WARNING: u32 = 101_000_001;

/// `rc_buffer_t`. It points into itself, so it never moves once `rcheevos` wrote it.
#[repr(C)]
struct Buffer {
    write: *mut u8,
    end: *mut u8,
    start: *mut u8,
    next: *mut u8,
    data: [u8; 256],
}

/// `rc_api_host_t`
#[repr(C)]
struct RawHost {
    host: *const c_char,
    media_host: *const c_char,
}

/// `rc_api_request_t`
#[repr(C)]
struct RawRequest {
    url: *const c_char,
    post_data: *const c_char,
    content_type: *const c_char,
    buffer: Buffer,
}

/// `rc_api_server_response_t`
#[repr(C)]
struct RawReply {
    body: *const c_char,
    body_length: usize,
    http_status_code: c_int,
}

/// `rc_api_response_t`
#[repr(C)]
struct Common {
    succeeded: c_int,
    error_message: *const c_char,
    error_code: *const c_char,
    buffer: Buffer,
}

/// `rc_api_login_request_t`
#[repr(C)]
struct LoginRequest {
    username: *const c_char,
    api_token: *const c_char,
    password: *const c_char,
}

/// `rc_api_login_response_t`
#[repr(C)]
struct LoginResponse {
    username: *const c_char,
    api_token: *const c_char,
    score: u32,
    score_softcore: u32,
    num_unread_messages: u32,
    display_name: *const c_char,
    avatar_url: *const c_char,
    avatar_last_updated: i64,
    common: Common,
}

/// `rc_api_fetch_game_sets_request_t`
#[repr(C)]
struct SetsRequest {
    username: *const c_char,
    api_token: *const c_char,
    game_id: u32,
    game_hash: *const c_char,
}

/// `rc_api_achievement_definition_t`
#[repr(C)]
struct Definition {
    id: u32,
    points: u32,
    category: u32,
    title: *const c_char,
    description: *const c_char,
    definition: *const c_char,
    author: *const c_char,
    badge_name: *const c_char,
    created: i64,
    updated: i64,
    kind: u32,
    rarity: f32,
    rarity_hardcore: f32,
    badge_url: *const c_char,
    badge_locked_url: *const c_char,
}

/// `rc_api_achievement_set_definition_t`
#[repr(C)]
struct SetDefinition {
    id: u32,
    game_id: u32,
    title: *const c_char,
    image_name: *const c_char,
    image_url: *const c_char,
    achievements: *const Definition,
    num_achievements: u32,
    leaderboards: *const u8,
    num_leaderboards: u32,
    kind: u8,
}

/// `rc_api_fetch_game_sets_response_t`
#[repr(C)]
struct SetsResponse {
    id: u32,
    console_id: u32,
    title: *const c_char,
    image_name: *const c_char,
    image_url: *const c_char,
    rich_presence_script: *const c_char,
    session_game_id: u32,
    sets: *const SetDefinition,
    num_sets: u32,
    common: Common,
}

/// `rc_api_fetch_user_unlocks_request_t`
#[repr(C)]
struct UnlocksRequest {
    username: *const c_char,
    api_token: *const c_char,
    game_id: u32,
    hardcore: u32,
}

/// `rc_api_fetch_user_unlocks_response_t`
#[repr(C)]
struct UnlocksResponse {
    achievement_ids: *const u32,
    num_achievement_ids: u32,
    common: Common,
}

/// `rc_api_award_achievement_request_t`
#[repr(C)]
struct AwardRequest {
    username: *const c_char,
    api_token: *const c_char,
    achievement_id: u32,
    hardcore: u32,
    game_hash: *const c_char,
    seconds_since_unlock: u32,
}

/// `rc_api_award_achievement_response_t`
#[repr(C)]
struct AwardResponse {
    awarded_achievement_id: u32,
    new_player_score: u32,
    new_player_score_softcore: u32,
    achievements_remaining: u32,
    common: Common,
}

/// `rc_api_fetch_image_request_t`
#[repr(C)]
struct ImageRequest {
    image_name: *const c_char,
    image_type: u32,
}

type Make<P> = unsafe extern "C" fn(*mut RawRequest, *const P, *const RawHost) -> c_int;
type Read<R> = unsafe extern "C" fn(*mut R, *const RawReply) -> c_int;

unsafe extern "C" {
    fn rc_buffer_destroy(buffer: *mut Buffer);
    fn rc_api_init_login_request_hosted(
        request: *mut RawRequest,
        parameters: *const LoginRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_process_login_server_response(
        response: *mut LoginResponse,
        reply: *const RawReply,
    ) -> c_int;
    fn rc_api_init_fetch_game_sets_request_hosted(
        request: *mut RawRequest,
        parameters: *const SetsRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_process_fetch_game_sets_server_response(
        response: *mut SetsResponse,
        reply: *const RawReply,
    ) -> c_int;
    fn rc_api_init_fetch_user_unlocks_request_hosted(
        request: *mut RawRequest,
        parameters: *const UnlocksRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_process_fetch_user_unlocks_server_response(
        response: *mut UnlocksResponse,
        reply: *const RawReply,
    ) -> c_int;
    fn rc_api_init_award_achievement_request_hosted(
        request: *mut RawRequest,
        parameters: *const AwardRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_process_award_achievement_server_response(
        response: *mut AwardResponse,
        reply: *const RawReply,
    ) -> c_int;
    fn rc_api_init_fetch_image_request_hosted(
        request: *mut RawRequest,
        parameters: *const ImageRequest,
        host: *const RawHost,
    ) -> c_int;
}

/// The service.
#[derive(Default)]
pub struct Service {
    host: Option<CString>,
}

/// Who asks: a player who is signed in.
pub struct Player {
    user: CString,
    token: CString,
}

/// What to send: with a body it is a `POST` of a form, without one a `GET`.
#[derive(PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub body: Option<String>,
}

/// Without the body, which has the password or the token.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// The account that a password opened.
#[derive(PartialEq, Eq)]
pub struct Login {
    pub user: String,
    pub name: String,
    pub token: String,
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Login")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// Achievements that the service keeps together, those of a game or some that add to them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Set {
    /// What to ask for the unlocks with.
    pub game: u32,
    pub achievements: Vec<Achievement>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Achievement {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub condition: String,
    /// The name of its picture.
    pub picture: String,
}

impl Player {
    /// None for a name or a token that is empty or holds a zero.
    pub fn new(user: &str, token: &str) -> Option<Self> {
        Some(Self {
            user: text(user)?,
            token: text(token)?,
        })
    }
}

impl Service {
    /// One that answers at `host` in the place of the real one, its scheme included.
    pub fn at(host: &str) -> Option<Self> {
        Some(Self {
            host: Some(text(host)?),
        })
    }

    /// Asks for a token. None when a part is empty or holds a zero, as for the others.
    pub fn log_in(&self, user: &str, password: &str) -> Option<Request> {
        let (user, password) = (text(user)?, text(password)?);
        let parameters = LoginRequest {
            username: user.as_ptr(),
            api_token: ptr::null(),
            password: password.as_ptr(),
        };
        self.request(rc_api_init_login_request_hosted, &parameters)
    }

    /// Asks for the achievements of the game that has this digest.
    pub fn sets(&self, player: &Player, digest: &str) -> Option<Request> {
        let digest = text(digest)?;
        let parameters = SetsRequest {
            username: player.user.as_ptr(),
            api_token: player.token.as_ptr(),
            game_id: 0,
            game_hash: digest.as_ptr(),
        };
        self.request(rc_api_init_fetch_game_sets_request_hosted, &parameters)
    }

    /// Asks for what the player unlocked in a [`Set`], in either mode.
    pub fn unlocks(&self, player: &Player, game: u32) -> Option<Request> {
        let parameters = UnlocksRequest {
            username: player.user.as_ptr(),
            api_token: player.token.as_ptr(),
            game_id: game,
            hardcore: 0,
        };
        self.request(rc_api_init_fetch_user_unlocks_request_hosted, &parameters)
    }

    /// Tells that the player unlocked an achievement `age` seconds ago, in the game that has
    /// this digest.
    pub fn unlock(
        &self,
        player: &Player,
        achievement: u32,
        digest: &str,
        age: u32,
    ) -> Option<Request> {
        let digest = text(digest)?;
        let parameters = AwardRequest {
            username: player.user.as_ptr(),
            api_token: player.token.as_ptr(),
            achievement_id: achievement,
            hardcore: 0,
            game_hash: digest.as_ptr(),
            seconds_since_unlock: age,
        };
        self.request(rc_api_init_award_achievement_request_hosted, &parameters)
    }

    /// Asks for the picture of an achievement, a PNG.
    pub fn picture(&self, name: &str) -> Option<Request> {
        let name = text(name)?;
        let parameters = ImageRequest {
            image_name: name.as_ptr(),
            image_type: PICTURE_OF_ACHIEVEMENT,
        };
        self.request(rc_api_init_fetch_image_request_hosted, &parameters)
    }

    fn request<P>(&self, make: Make<P>, parameters: &P) -> Option<Request> {
        let host = self.host.as_ref().map(|host| RawHost {
            host: host.as_ptr(),
            media_host: ptr::null(),
        });
        let mut request = MaybeUninit::<RawRequest>::zeroed();
        // SAFETY: `rcheevos` takes no host for the real one, reads parameters that live during
        // the call, and writes a request, whose zeros are valid too. The request stays where
        // it is until its buffer is destroyed, after its texts were copied.
        unsafe {
            let made = make(
                request.as_mut_ptr(),
                parameters,
                host.as_ref().map_or(ptr::null(), ptr::from_ref),
            );
            let raw = request.assume_init_mut();
            let result = (made == OK).then(|| Request {
                url: string(raw.url),
                body: (!raw.post_data.is_null()).then(|| string(raw.post_data)),
            });
            rc_buffer_destroy(&raw mut raw.buffer);
            result
        }
    }
}

/// What answered [`Service::log_in`] with the status 200. None when it makes no sense, as for
/// the others.
pub fn read_login(body: &[u8]) -> Option<Login> {
    read(
        rc_api_process_login_server_response,
        |response| &raw mut response.common,
        body,
        // SAFETY: a response that succeeded has these texts.
        |response: &LoginResponse| unsafe {
            Login {
                user: string(response.username),
                name: string(response.display_name),
                token: string(response.api_token),
            }
        },
    )
}

/// What answered [`Service::sets`], without the achievements that are not finished and the
/// messages about the client.
pub fn read_sets(body: &[u8]) -> Option<Vec<Set>> {
    read(
        rc_api_process_fetch_game_sets_server_response,
        |response| &raw mut response.common,
        body,
        // SAFETY: a response that succeeded has as many sets and achievements as it says, and
        // their texts.
        |response: &SetsResponse| unsafe {
            array(response.sets, response.num_sets)
                .iter()
                .map(|set| Set {
                    game: set.game_id,
                    achievements: array(set.achievements, set.num_achievements)
                        .iter()
                        .filter(|achievement| {
                            achievement.category == FINISHED && achievement.id < FIRST_WARNING
                        })
                        .map(|achievement| Achievement {
                            id: achievement.id,
                            title: string(achievement.title),
                            description: string(achievement.description),
                            condition: string(achievement.definition),
                            picture: string(achievement.badge_name),
                        })
                        .collect(),
                })
                .collect()
        },
    )
}

/// What answered [`Service::unlocks`].
pub fn read_unlocks(body: &[u8]) -> Option<Vec<u32>> {
    read(
        rc_api_process_fetch_user_unlocks_server_response,
        |response| &raw mut response.common,
        body,
        // SAFETY: a response that succeeded has as many ids as it says.
        |response: &UnlocksResponse| unsafe {
            array(response.achievement_ids, response.num_achievement_ids)
                .iter()
                .copied()
                .filter(|&id| id < FIRST_WARNING)
                .collect()
        },
    )
}

/// What answered [`Service::unlock`]: whether the account has the achievement, now or from
/// before.
pub fn read_unlock(body: &[u8]) -> Option<bool> {
    read_any(
        rc_api_process_award_achievement_server_response,
        |response| &raw mut response.common,
        body,
        |_: &AwardResponse| (),
    )
    .map(|taken| taken.is_some())
}

/// What `take` finds in a response that succeeded.
fn read<R, T>(
    process: Read<R>,
    common: fn(&mut R) -> *mut Common,
    body: &[u8],
    take: impl FnOnce(&R) -> T,
) -> Option<T> {
    read_any(process, common, body, take).flatten()
}

/// The same, or `Some(None)` for one that says that it failed.
fn read_any<R, T>(
    process: Read<R>,
    common: fn(&mut R) -> *mut Common,
    body: &[u8],
    take: impl FnOnce(&R) -> T,
) -> Option<Option<T>> {
    let body = CString::new(body).ok()?;
    let reply = RawReply {
        body: body.as_ptr(),
        body_length: body.as_bytes().len(),
        http_status_code: 200,
    };
    let mut response = MaybeUninit::<R>::zeroed();
    // SAFETY: the body lives during the call, which writes a response, whose zeros are valid
    // too: numbers and pointers. The response stays where it is until its buffer is destroyed,
    // after `take` copied what it wants.
    unsafe {
        let result = process(response.as_mut_ptr(), &reply);
        let response = response.assume_init_mut();
        let common = common(response);
        let taken = (result == OK).then(|| ((*common).succeeded != 0).then(|| take(response)));
        rc_buffer_destroy(&raw mut (*common).buffer);
        taken
    }
}

/// `value` for `rcheevos`; None when it is empty or holds a zero.
fn text(value: &str) -> Option<CString> {
    CString::new(value).ok().filter(|text| !text.is_empty())
}

/// # Safety
/// `text` must be null or end with a zero.
unsafe fn string(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: as above.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

/// # Safety
/// Unless `count` is 0, `items` must point to as many, which outlive the result.
unsafe fn array<'a, T>(items: *const T, count: u32) -> &'a [T] {
    if items.is_null() || count == 0 {
        return &[];
    }
    // SAFETY: as above.
    unsafe { slice::from_raw_parts(items, count as usize) }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const DIGEST: &str = "900150983cd24fb0d6963f7d28e17f72";

    fn body(request: Option<Request>) -> Result<String, &'static str> {
        request.and_then(|request| request.body).ok_or("no body")
    }

    #[test]
    fn requests_go_to_the_service_in_casual_mode() -> TestResult {
        let service = Service::default();
        let player = Player::new("Ada", "secret").ok_or("no player")?;
        let request = service.log_in("Ada", "a&b c").ok_or("no request")?;
        assert_eq!(request.url, "https://retroachievements.org/dorequest.php");
        assert_eq!(request.body.as_deref(), Some("r=login2&u=Ada&p=a%26b+c"));
        assert_eq!(
            body(service.sets(&player, DIGEST))?,
            format!("r=achievementsets&u=Ada&t=secret&m={DIGEST}")
        );
        assert_eq!(
            body(service.unlocks(&player, 5))?,
            "r=unlocks&u=Ada&t=secret&g=5&h=0"
        );
        let unlock = body(service.unlock(&player, 7, DIGEST, 60))?;
        let signature = unlock.strip_prefix(&format!(
            "r=awardachievement&u=Ada&t=secret&a=7&h=0&m={DIGEST}&o=60&v="
        ));
        // The MD5 of "7Ada0760", as the service computes it.
        assert_eq!(signature, Some("5bc48bb7e1c3fa159573ee52d5afbe29"));
        let picture = service.picture("00042").ok_or("no request")?;
        assert_eq!(
            picture.url,
            "https://media.retroachievements.org/Badge/00042.png"
        );
        assert_eq!(picture.body, None);
        Ok(())
    }

    #[test]
    fn a_request_is_long_enough_for_what_it_holds() -> TestResult {
        let password = "é".repeat(5_000);
        let request = body(Service::default().log_in("Ada", &password))?;
        assert_eq!(request.len(), "r=login2&u=Ada&p=".len() + 5_000 * 6);
        Ok(())
    }

    #[test]
    fn nothing_is_asked_without_a_name_or_with_a_zero() {
        let service = Service::default();
        assert!(service.log_in("", "p").is_none());
        assert!(service.log_in("Ada", "p\0").is_none());
        assert!(service.picture("").is_none());
        assert!(Player::new("Ada", "").is_none());
    }

    #[test]
    fn a_secret_is_never_printed() -> TestResult {
        let request = Service::default().log_in("Ada", "secret").ok_or("none")?;
        let login = Login {
            user: "Ada".to_owned(),
            name: "Ada".to_owned(),
            token: "secret".to_owned(),
        };
        assert!(!format!("{request:?} {login:?}").contains("secret"));
        Ok(())
    }

    #[test]
    fn a_login_gives_the_token() {
        let login = read_login(
            br#"{"Success":true,"User":"Ada","AvatarUrl":"https://a/b.png","AvatarUpdatedAt":5,
                "Token":"secret","Score":1,"SoftcoreScore":2,"Messages":0}"#,
        );
        let expected = Login {
            user: "Ada".to_owned(),
            name: "Ada".to_owned(),
            token: "secret".to_owned(),
        };
        assert_eq!(login, Some(expected));
    }

    #[test]
    fn the_sets_of_a_game_come_without_what_is_no_achievement() {
        let achievement = |id: u32, flags: u32| {
            format!(
                r#"{{"ID":{id},"Title":"T\u00e9 {id}","Description":"D","Flags":{flags},"Points":5,
                    "MemAddr":"0xH0010={id}","Author":"A","BadgeName":"p{id}",
                    "Created":1,"Modified":2}}"#
            )
        };
        let set = |game: u32, achievements: &[String]| {
            format!(
                r#"{{"AchievementSetId":{game},"GameId":{game},"Title":"S","Type":"core",
                    "ImageIconUrl":"https://a/i.png","Achievements":[{}],"Leaderboards":[]}}"#,
                achievements.join(",")
            )
        };
        let sets = [
            set(
                5,
                &[
                    achievement(FIRST_WARNING, 3),
                    achievement(1, 3),
                    achievement(2, 5),
                ],
            ),
            set(6, &[achievement(3, 3)]),
        ];
        let body = format!(
            r#"{{"Success":true,"GameId":5,"Title":"G","ConsoleId":7,
                "ImageIconUrl":"https://a/i.png","Sets":[{}],"Warning":"unknown client"}}"#,
            sets.join(",")
        );
        let expected = |id: u32| Achievement {
            id,
            title: format!("Té {id}"),
            description: "D".to_owned(),
            condition: format!("0xH0010={id}"),
            picture: format!("p{id}"),
        };
        assert_eq!(
            read_sets(body.as_bytes()),
            Some(vec![
                Set {
                    game: 5,
                    achievements: vec![expected(1)]
                },
                Set {
                    game: 6,
                    achievements: vec![expected(3)]
                },
            ])
        );
        for end in 0..body.len() {
            assert_eq!(read_sets(&body.as_bytes()[..end]), None, "cut at {end}");
        }
    }

    #[test]
    fn unlocks_come_without_the_message_about_the_client() {
        let read = |ids: &str| {
            read_unlocks(format!(r#"{{"Success":true,"UserUnlocks":[{ids}]}}"#).as_bytes())
        };
        assert_eq!(read("1,101000001,9"), Some(vec![1, 9]));
        assert_eq!(read(""), Some(vec![]));
        assert_eq!(read_unlocks(b"<html>"), None);
    }

    #[test]
    fn an_achievement_that_the_account_has_already_is_unlocked() {
        for (body, expected) in [
            (r#"{"Success":true,"AchievementID":7}"#, Some(true)),
            (
                r#"{"Success":false,"Error":"User already has this achievement unlocked."}"#,
                Some(true),
            ),
            (
                r#"{"Success":false,"Error":"This one is refused."}"#,
                Some(false),
            ),
            ("<html>", None),
            ("", None),
        ] {
            assert_eq!(read_unlock(body.as_bytes()), expected, "{body}");
        }
    }
}
