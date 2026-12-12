use std::{path::PathBuf, sync::Arc, time::Instant};

use flanforge_config_model::{Config, UpdaterConfig};
use flanforge_manager::AllocationManager;
use flanforge_update::{DEFAULT_PUBLIC_KEY, HOST_ASSET, artifact_url, ensure_digest, public_key};
use flanforge_wire::{
    HostUpdateAccepted, HostUpdateCheck, HostUpdateInstall, HostUpdateJournal, HostUpdateStatus,
};
use tokio_util::sync::CancellationToken;

use super::{
    PendingInstall, UpdateError,
    detach::detached,
    error::conflict,
    fetch::Fetcher,
    journal::{Journal, Phase},
    preflight,
    selection::{Checked, is_install_needed, signed_digest},
    target::Target,
};

/// Owns one daemon's self-update: at most one check or install runs at a time, and an
/// accepted install waits in `pending` for the daemon to drain and hand it to `execute`.
#[derive(Clone, Debug)]
pub struct UpdateController(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    config: UpdaterConfig,
    key: String,
    current: &'static str,
    state_dir: PathBuf,
    manager: AllocationManager,
    fetcher: Fetcher,
    running: tokio::sync::Mutex<()>,
    checked: std::sync::Mutex<Option<Checked>>,
    pending: std::sync::Mutex<Option<PendingInstall>>,
    restart: CancellationToken,
}

impl UpdateController {
    /// # Errors
    ///
    /// Returns `Invalid` for an enabled updater whose release key does not parse.
    pub fn new(
        config: &Config,
        current: &'static str,
        manager: AllocationManager,
    ) -> Result<Self, UpdateError> {
        let key = config
            .updater
            .public_key
            .as_deref()
            .unwrap_or(DEFAULT_PUBLIC_KEY)
            .trim()
            .to_owned();
        if config.updater.enabled {
            public_key(&key)?;
        }
        Ok(Self(Arc::new(Inner {
            config: config.updater.clone(),
            key,
            current,
            state_dir: config.runtime.state_dir.clone(),
            manager,
            fetcher: Fetcher::new(config)?,
            running: tokio::sync::Mutex::new(()),
            checked: std::sync::Mutex::default(),
            pending: std::sync::Mutex::default(),
            restart: CancellationToken::new(),
        })))
    }

    /// The bearer credential file for the network routes, when the updater offers them.
    #[must_use]
    pub fn token_file(&self) -> Option<&std::path::Path> {
        self.0
            .config
            .token_file
            .as_deref()
            .filter(|_| self.0.config.enabled)
    }

    /// Resolves once an install was accepted and the daemon should drain.
    pub async fn restart_requested(&self) {
        self.0.restart.cancelled().await;
    }

    #[must_use]
    pub fn take_pending(&self) -> Option<PendingInstall> {
        self.0
            .pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.take())
    }

    fn is_pending(&self) -> bool {
        self.0
            .pending
            .lock()
            .map_or(true, |pending| pending.is_some())
    }

    /// Why an install would be refused right now; empty means it would proceed.
    async fn blocked(&self) -> Vec<String> {
        let mut blocked = Vec::new();
        if !self.0.config.enabled {
            blocked.push("the updater is disabled".to_owned());
        }
        if HOST_ASSET.is_none() {
            blocked.push("no release is published for this platform".to_owned());
        }
        match Target::current() {
            Ok(target) => {
                if let Err(error) = preflight::ensure_signature(&target.path, None).await {
                    blocked.push(error.to_string());
                }
            }
            Err(error) => blocked.push(error.to_string()),
        }
        let in_flight = self.0.manager.in_flight_count().await;
        if in_flight > 0 {
            blocked.push(format!(
                "{in_flight} allocation(s) in flight; install when idle"
            ));
        }
        if self.is_pending() {
            blocked.push("an update is already pending".to_owned());
        }
        blocked
    }

    pub async fn status(&self) -> HostUpdateStatus {
        let checked = self
            .0
            .checked
            .lock()
            .ok()
            .and_then(|checked| checked.clone())
            .filter(Checked::is_fresh);
        let journal = Journal::read(&self.0.state_dir).ok().flatten();
        HostUpdateStatus {
            enabled: self.0.config.enabled,
            current_version: self.0.current.to_owned(),
            available: checked.is_some(),
            version: checked.as_ref().map(|checked| checked.version.clone()),
            release_id: checked.map(|checked| checked.release_id),
            blocked: self.blocked().await,
            in_progress: self.is_pending()
                || journal
                    .as_ref()
                    .is_some_and(|journal| journal.phase.is_in_progress()),
            last_update: journal.map(|journal| HostUpdateJournal {
                version: journal.version,
                phase: journal.phase.as_str().to_owned(),
                message: journal.message,
            }),
        }
    }

    /// Verifies one exact release's signature and checksum file for this host and selects it.
    ///
    /// # Errors
    ///
    /// Returns `Invalid`, `Conflict` (disabled, downgrade, busy) or `Upstream` (release).
    pub async fn check(&self, input: HostUpdateCheck) -> Result<HostUpdateStatus, UpdateError> {
        flanforge_trace_context::operation_result(
            flanforge_trace_context::Operation::UpdateCheck,
            self.check_now(input),
        )
        .await
    }

    async fn check_now(&self, input: HostUpdateCheck) -> Result<HostUpdateStatus, UpdateError> {
        let needed = is_install_needed(self.0.current, &input.version, input.allow_downgrade)?;
        if !self.0.config.enabled {
            return Err(conflict("the updater is disabled"));
        }
        let _running = self
            .0
            .running
            .try_lock()
            .map_err(|_| conflict("an update check or install is already running"))?;
        let selected = if needed {
            let asset =
                HOST_ASSET.ok_or_else(|| conflict("no release is published for this platform"))?;
            let release_id = signed_digest(
                &self.0.fetcher,
                &self.0.config,
                &self.0.key,
                asset,
                &input.version,
            )
            .await?;
            Some(Checked {
                version: input.version.clone(),
                release_id,
                at: Instant::now(),
            })
        } else {
            None
        };
        tracing::info!(version = %input.version, is_available = selected.is_some(), "update check verified");
        if let Ok(mut checked) = self.0.checked.lock() {
            *checked = selected;
        }
        Ok(self.status().await)
    }

    /// Downloads and stages the selected release, then asks the daemon to drain and restart.
    ///
    /// # Errors
    ///
    /// Returns `Invalid`, `Conflict` (no selection, blocked, busy) or `Upstream` (release).
    pub async fn install(
        &self,
        input: HostUpdateInstall,
    ) -> Result<HostUpdateAccepted, UpdateError> {
        let controller = self.clone();
        // The staging outlives a dropped caller, so it carries the request's trace with it.
        detached(flanforge_trace_context::in_current_context(async move {
            flanforge_trace_context::operation_result(
                flanforge_trace_context::Operation::UpdateStage,
                controller.install_now(input),
            )
            .await
        }))
        .await
    }

    async fn install_now(
        &self,
        input: HostUpdateInstall,
    ) -> Result<HostUpdateAccepted, UpdateError> {
        ensure_digest(&input.release_id)?;
        let _running = self
            .0
            .running
            .try_lock()
            .map_err(|_| conflict("an update check or install is already running"))?;
        let checked = self
            .0
            .checked
            .lock()
            .ok()
            .and_then(|checked| checked.clone())
            .filter(|checked| checked.release_id == input.release_id && checked.is_fresh())
            .ok_or_else(|| conflict("no current check selected this release; check again"))?;
        let blocked = self.blocked().await;
        if !blocked.is_empty() {
            return Err(conflict(blocked.join("; ")));
        }
        let asset =
            HOST_ASSET.ok_or_else(|| conflict("no release is published for this platform"))?;
        let signed = signed_digest(
            &self.0.fetcher,
            &self.0.config,
            &self.0.key,
            asset,
            &checked.version,
        )
        .await?;
        if signed != checked.release_id {
            return Err(conflict("the release changed since the check; check again"));
        }
        let target = Target::current()?;
        let staged = target.stage()?.into_temp_path();
        let state_dir = &self.0.state_dir;
        Journal::record(
            state_dir,
            &checked.version,
            Phase::Downloading,
            "Downloading the signed release",
            Some(staged.to_path_buf()),
        );
        match self.stage(&target, &staged, asset, &checked).await {
            Ok(()) => {}
            Err(error) => {
                Journal::record(
                    state_dir,
                    &checked.version,
                    Phase::Failed,
                    &error.to_string(),
                    None,
                );
                return Err(error);
            }
        }
        Journal::record(
            state_dir,
            &checked.version,
            Phase::Preparing,
            "Verified release staged; draining",
            Some(staged.to_path_buf()),
        );
        let pending = PendingInstall {
            staged,
            target,
            version: checked.version.clone(),
            state_dir: state_dir.clone(),
        };
        let mut slot =
            self.0.pending.lock().map_err(|_| {
                UpdateError::Internal("the pending update state is poisoned".into())
            })?;
        *slot = Some(pending);
        drop(slot);
        tracing::info!(version = %checked.version, "update accepted; draining for a restart");
        self.0.restart.cancel();
        Ok(HostUpdateAccepted {
            status: "restarting".into(),
            version: checked.version,
        })
    }

    // Everything that can still fail before the daemon commits to the restart.
    async fn stage(
        &self,
        target: &Target,
        staged: &std::path::Path,
        asset: &str,
        checked: &Checked,
    ) -> Result<(), UpdateError> {
        let url = artifact_url(&self.0.config.release_url_template, &checked.version, asset)?;
        let digest = self.0.fetcher.download(&url, staged).await?;
        if digest != checked.release_id {
            return Err(UpdateError::Upstream(
                "the downloaded binary does not match the signed SHA-256".into(),
            ));
        }
        preflight::ensure_version(staged, &checked.version).await?;
        preflight::ensure_signature(&target.path, Some(staged)).await?;
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(staged, std::fs::Permissions::from_mode(target.mode))?;
        }
        if let Err(in_flight) = self.0.manager.ensure_closed_when_idle().await {
            return Err(conflict(format!(
                "{in_flight} allocation(s) in flight; install when idle"
            )));
        }
        Ok(())
    }
}
