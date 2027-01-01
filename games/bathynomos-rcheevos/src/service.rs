//! The requests that RetroAchievements takes, in its casual mode. Nothing here opens a
//! connection. What the service answers is not read by `rcheevos`, which trusts it: an answer
//! that is not of the expected form has it use memory that it did not write.

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::fmt;
use std::mem::MaybeUninit;
use std::ptr;

const OK: c_int = 0;
/// `RC_IMAGE_TYPE_ACHIEVEMENT`
const PICTURE_OF_ACHIEVEMENT: u32 = 2;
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

/// `rc_api_login_request_t`
#[repr(C)]
struct LoginRequest {
    username: *const c_char,
    api_token: *const c_char,
    password: *const c_char,
}

/// `rc_api_fetch_game_sets_request_t`
#[repr(C)]
struct SetsRequest {
    username: *const c_char,
    api_token: *const c_char,
    game_id: u32,
    game_hash: *const c_char,
}

/// `rc_api_fetch_user_unlocks_request_t`
#[repr(C)]
struct UnlocksRequest {
    username: *const c_char,
    api_token: *const c_char,
    game_id: u32,
    hardcore: u32,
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

/// `rc_api_fetch_image_request_t`
#[repr(C)]
struct ImageRequest {
    image_name: *const c_char,
    image_type: u32,
}

type Make<P> = unsafe extern "C" fn(*mut RawRequest, *const P, *const RawHost) -> c_int;

unsafe extern "C" {
    fn rc_buffer_destroy(buffer: *mut Buffer);
    fn rc_api_init_login_request_hosted(
        request: *mut RawRequest,
        parameters: *const LoginRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_init_fetch_game_sets_request_hosted(
        request: *mut RawRequest,
        parameters: *const SetsRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_init_fetch_user_unlocks_request_hosted(
        request: *mut RawRequest,
        parameters: *const UnlocksRequest,
        host: *const RawHost,
    ) -> c_int;
    fn rc_api_init_award_achievement_request_hosted(
        request: *mut RawRequest,
        parameters: *const AwardRequest,
        host: *const RawHost,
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
            let raw = request.as_mut_ptr();
            let result = (made == OK).then(|| Request {
                url: string((*raw).url),
                body: (!(*raw).post_data.is_null()).then(|| string((*raw).post_data)),
            });
            rc_buffer_destroy(&raw mut (*raw).buffer);
            result
        }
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
        assert!(!format!("{request:?}").contains("secret"));
        Ok(())
    }
}
