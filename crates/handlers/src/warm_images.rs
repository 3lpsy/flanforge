use flanforge_identifiers::ProfileName;
use flanforge_wire::{WarmImageReapRequest, WarmImageReapResult, WarmImageRetiredView};

use crate::{WebuiFault, WebuiServices, views};

/// Retires only recorded, unused warm images for one validated profile.
///
/// # Errors
/// Returns an input error, conflict, or backend proof failure.
pub async fn reap(
    services: &WebuiServices,
    actor: &str,
    profile: &str,
    request: WarmImageReapRequest,
) -> Result<WarmImageReapResult, WebuiFault> {
    let profile = ProfileName::new(profile).map_err(|_| WebuiFault::Invalid("invalid profile"))?;
    tracing::info!(%profile, mode = ?request.mode, actor, "webui warm retirement requested");
    let retired = services.manager.reap_warm(&profile, request.mode).await?;
    let status = services.manager.status_snapshot().await;
    Ok(WarmImageReapResult {
        images: status
            .warm_images
            .iter()
            .map(views::warm_image_view)
            .collect(),
        retired: retired
            .into_iter()
            .map(|item| WarmImageRetiredView {
                profile: item.profile.to_string(),
                generation: item.generation,
                age_seconds: item.age_seconds,
                is_deleted: item.is_deleted,
                reason: item.reason,
            })
            .collect(),
    })
}
