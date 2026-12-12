use flanforge_config_model::{Config, Profile};
use flanforge_core::{
    Allocation, AllocationId, AllocationMode, AllocationRequest, ForgejoClaims, HotDrainReason,
    HotLane, RequestOptions, is_regeneration_workflow, resolve_hot_age, resolve_mode, resolve_size,
};
use validator::Validate;

use super::super::{
    AllocationManager, ManagerError, SourceSelection, hot::HotContext, resolve::profile,
};

impl AllocationManager {
    /// Authorizes the request against its profile and resolves everything the
    /// admission fold and the record both need. No host, no store, no lock:
    /// this is the phase that can refuse on policy alone. The one Forgejo branch
    /// read refuses only a profile that requires a protected ref; otherwise an
    /// unprotected answer boots a regeneration cold and picks the hot lane.
    pub(super) async fn authorize(
        &self,
        config: &Config,
        request: &AllocationRequest,
        options: RequestOptions,
        claims: &ForgejoClaims,
    ) -> Result<Resolved, ManagerError> {
        request
            .validate()
            .map_err(|_| ManagerError::InvalidRequest)?;
        let profile = profile(config, request)?;
        claims.ensure_authorized(&profile, request)?;
        // Both ceilings are rejections rather than clamps: silently granting
        // less than a workflow asked for is worse than refusing.
        let size =
            resolve_size(options, &profile).map_err(|_| ManagerError::RequestExceedsProfile)?;
        let age_seconds = resolve_hot_age(options.hot, &profile)
            .map_err(|_| ManagerError::RequestExceedsProfile)?;
        let workflow_file = claims.workflow_file().unwrap_or_default();
        let is_regeneration = is_regeneration_workflow(&profile, workflow_file);
        let is_hot_requested =
            options.hot.is_retaining() && profile.hot.is_some_and(|hot| hot.enabled);
        // One Forgejo read answers every question that needs it, and only when asked.
        let branch_protection =
            if is_regeneration || profile.require_protected_ref || is_hot_requested {
                self.branch_protection(request, claims).await
            } else {
                Some(false)
            };
        let is_branch_protected = branch_protection.unwrap_or(false);
        claims.ensure_protected_ref(&profile, is_branch_protected)?;
        let is_trusted_producer =
            is_regeneration && claims.is_trusted_producer(is_branch_protected);
        let mode = resolve_mode(options, &profile, workflow_file, is_trusted_producer);
        if is_regeneration && !is_trusted_producer {
            tracing::warn!(
                repository = %request.repository,
                profile = %request.profile,
                event = %claims.event_name,
                git_ref = %claims.git_ref,
                "regeneration workflow ran from an unprotected ref or a fork event; allocating cold, the warm image is kept"
            );
        }
        let source = self.resolve_source(&request.profile, &profile, mode).await;
        // The guest's disk is floored at its base, so that floor is what the
        // budget must reserve and what the record has to carry.
        let size = self.effective_size(size, &request.profile, &source).await;
        tracing::debug!(
            repository = %request.repository,
            profile = %request.profile,
            run_id = request.run_id,
            run_attempt = request.run_attempt,
            ?mode,
            source = %source.name,
            "allocation request authorized"
        );
        Ok(Resolved {
            // An unreadable answer leaves no lane, so a run Forgejo protects is
            // never pooled with branch runs on a guess.
            lane: branch_protection.map(|is_branch_protected| {
                HotLane::from_protected(claims.is_protected_run(is_branch_protected))
            }),
            profile,
            size,
            mode,
            source,
            age_seconds,
        })
    }

    /// Runs everything a `hot` request asks for *before* admission folds, and
    /// answers whether this allocation may claim or retain a machine.
    ///
    /// The eviction and the capacity yield both have to happen here rather
    /// than after, and the ordering is load-bearing rather than tidy. On a host
    /// with `max_running_vms = 1` and one retained machine holding the only
    /// slot, a deferred teardown deadlocks: the incoming allocation cannot be
    /// admitted until the slot is free, the slot is not freed until the
    /// allocation completes, and nothing but the reaper's one-hour age floor
    /// can break the cycle. Freeing the slot first makes it unformable.
    pub(super) async fn prepare_hot(
        &self,
        config: &Config,
        request: &AllocationRequest,
        resolved: &Resolved,
        options: RequestOptions,
    ) -> Option<HotContext> {
        // The workflow is the authority on when a hot session ends, and it says
        // so explicitly: only `hot: "evict"` tears the pool down. A run that
        // simply does not mention hot leaves every retained machine alone,
        // because it may be one another workflow is relying on.
        if options.hot.is_evicting() {
            self.ensure_hot_evicted_for(&request.profile, HotDrainReason::EvictRequested)
                .await;
        }
        // A retained machine is a cache, and a cache yields under pressure.
        // Without this, one machine on a one-slot host refuses every allocation
        // until it ages out.
        self.ensure_hot_yielded(config, resolved.size).await;
        match (resolved.mode, resolved.lane) {
            (AllocationMode::Cold | AllocationMode::Warm, Some(lane))
                if options.hot.is_retaining() =>
            {
                self.hot_context(
                    config,
                    &request.profile,
                    &resolved.profile,
                    lane,
                    resolved.age_seconds,
                    resolved.size,
                )
                .await
            }
            _ => None,
        }
    }

    /// Forgejo signs `ref_protected` false for every run, so admission asks
    /// Forgejo about the run's branch. A fork event or a signed `true` skips the
    /// lookup: neither answer could change. None when Forgejo cannot answer.
    async fn branch_protection(
        &self,
        request: &AllocationRequest,
        claims: &ForgejoClaims,
    ) -> Option<bool> {
        if claims.is_fork_event() || claims.is_ref_protected() {
            return Some(false);
        }
        self.inner
            .branches
            .branch_protection(&request.repository, &claims.git_ref)
            .await
    }

    /// Returns an allocation after rechecking the caller's signed claims. The
    /// protected-ref rule was settled at admission for this same run.
    ///
    /// # Errors
    ///
    /// Returns an error when the allocation is absent or unauthorized.
    pub async fn get_authorized(
        &self,
        id: AllocationId,
        claims: &ForgejoClaims,
    ) -> Result<Allocation, ManagerError> {
        let allocation = self.get(id).await?;
        let config = self.inner.config.current();
        let profile = profile(&config, &allocation.request)?;
        claims.ensure_authorized(&profile, &allocation.request)?;
        Ok(allocation)
    }

    /// Requests cancellation after rechecking the caller's signed claims.
    ///
    /// # Errors
    ///
    /// Returns an error when the allocation is absent or unauthorized.
    pub async fn cancel_authorized(
        &self,
        id: AllocationId,
        claims: &ForgejoClaims,
    ) -> Result<Allocation, ManagerError> {
        let allocation = self.get_authorized(id, claims).await?;
        if allocation.state.is_terminal() {
            return Ok(allocation);
        }
        self.cancel_by_id(id).await
    }
}

/// Everything `authorize` settled: the policy decisions the admission fold and
/// the record both read, none of which needs a host or a lock.
pub(super) struct Resolved {
    pub(super) profile: Profile,
    pub(super) size: flanforge_core::GuestSize,
    pub(super) mode: AllocationMode,
    pub(super) source: SourceSelection,
    /// None when the lane could not be decided, which admits no hot machine.
    pub(super) lane: Option<HotLane>,
    pub(super) age_seconds: Option<u64>,
}

/// Persist the default so a later profile edit cannot change an admitted job's binding.
pub(super) fn with_selected_job(
    mut request: AllocationRequest,
    profile: &Profile,
) -> AllocationRequest {
    request
        .job_name
        .get_or_insert_with(|| profile.job_name.clone());
    request
}
