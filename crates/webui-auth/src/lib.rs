//! Web UI credential mechanics: argon2id password hashing with a
//! timing-equalized verify path run off the async workers, a per-account
//! login budget, and opaque session tokens whose stored form
//! is a SHA-256 hash. The OIDC relying-party flow lives in `oidc`.

mod password;
mod session;
mod throttle;

pub mod oidc;

pub use password::{
    CredentialError, hash_password, hash_password_bounded, verify_password,
    verify_password_or_dummy, verify_password_or_dummy_bounded,
};
pub use session::{
    SESSION_COOKIE_NAME, SessionToken, TokenError, clearing_cookie, cookie_token_hashes,
    hash_token, mint_session_token, session_cookie,
};
pub use throttle::{LoginThrottle, LoginThrottled};

#[cfg(test)]
mod tests;
