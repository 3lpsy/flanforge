use async_trait::async_trait;
use flanforge_identifiers::RepositoryName;

/// Answers whether Forgejo protects the branch a run is on. Forgejo signs the
/// `ref_protected` claim as false for every run, so admission decides from this.
#[async_trait]
pub trait BranchProtection: std::fmt::Debug + Send + Sync {
    /// None when the answer cannot be read; each caller fails closed on that.
    async fn branch_protection(&self, repository: &RepositoryName, git_ref: &str) -> Option<bool>;
}

/// Reports every branch unprotected: the manager outside the daemon trusts
/// only the signed claim.
#[derive(Debug)]
pub struct NoBranchProtection;

#[async_trait]
impl BranchProtection for NoBranchProtection {
    async fn branch_protection(
        &self,
        _repository: &RepositoryName,
        _git_ref: &str,
    ) -> Option<bool> {
        Some(false)
    }
}
