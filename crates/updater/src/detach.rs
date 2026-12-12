use std::future::Future;

use super::UpdateError;

/// Runs `work` on its own task. hyper drops a handler whose client disconnects, and an
/// install dropped halfway would leave its journal in progress, so only the wait is dropped.
pub(crate) async fn detached<T: Send + 'static>(
    work: impl Future<Output = Result<T, UpdateError>> + Send + 'static,
) -> Result<T, UpdateError> {
    tokio::spawn(work)
        .await
        .map_err(|_| UpdateError::Internal("the install task stopped".into()))?
}
