//! The `sub` claim Forgejo signs, in both of its repository spellings.

use super::ForgejoClaims;

impl ForgejoClaims {
    /// Whether `sub` is exactly one of the two subjects Forgejo signs for this
    /// run: the repository by name, or by name and immutable ID. Both are
    /// rebuilt from the token's other claims, so neither admits another repository.
    pub(super) fn is_subject_consistent(&self) -> bool {
        let trigger = if self.event_name == "pull_request" {
            "pull_request".to_owned()
        } else {
            format!("ref:{}", self.git_ref)
        };
        self.sub == format!("repo:{}:{trigger}", self.repository)
            || self
                .identified_repository()
                .is_some_and(|repository| self.sub == format!("repo:{repository}:{trigger}"))
    }

    /// `<owner>-<owner id>/<name>-<repository id>`, the spelling of a repository
    /// whose Actions were enabled on Forgejo 16 or later. None without both ID claims.
    fn identified_repository(&self) -> Option<String> {
        let (owner, name) = self.repository.split_once('/')?;
        let owner_id = self.repository_owner_id.as_deref()?;
        let repository_id = self.repository_id.as_deref()?;
        Some(format!("{owner}-{owner_id}/{name}-{repository_id}"))
    }
}
