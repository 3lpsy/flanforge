/// `Invalid` is the caller's input; `Rejected` is a release that failed verification.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReleaseError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    Rejected(&'static str),
}
