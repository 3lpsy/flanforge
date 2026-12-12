use thiserror::Error;

use crate::entities::user;

/// Where an account's identity is held. Serialized into the `auth_source`
/// column and the API as its token.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthSource {
    Authdb,
    Oidc,
}

impl AuthSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Authdb => "authdb",
            Self::Oidc => "oidc",
        }
    }

    pub(super) fn parse_public(value: &str) -> Option<Self> {
        Self::parse(value)
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "authdb" => Some(Self::Authdb),
            "oidc" => Some(Self::Oidc),
            _ => None,
        }
    }
}

/// One account, without its credential.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserRecord {
    pub id: i64,
    pub username: String,
    pub auth_source: AuthSource,
    pub created_at_unix: i64,
}

#[derive(Debug, Error)]
pub enum UserError {
    #[error("database operation failed: {0}")]
    Db(String),
    #[error("username is already taken")]
    UsernameTaken,
    #[error("no such user")]
    NotFound,
    #[error("the account is managed by the identity provider")]
    ProviderManaged,
}

pub(super) fn db_error(source: &sea_orm::DbErr) -> UserError {
    UserError::Db(source.to_string())
}

pub(super) fn record(model: &user::Model) -> Option<UserRecord> {
    Some(UserRecord {
        id: model.id,
        username: model.username.clone(),
        auth_source: AuthSource::parse(&model.auth_source)?,
        created_at_unix: model.created_at_unix,
    })
}

pub(super) fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(super) fn is_unique_violation(error: &sea_orm::DbErr) -> bool {
    error.to_string().to_ascii_lowercase().contains("unique")
}

pub(super) fn classify_unique(error: &sea_orm::DbErr) -> UserError {
    if is_unique_violation(error) {
        UserError::UsernameTaken
    } else {
        db_error(error)
    }
}
