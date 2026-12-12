/// The instrumentation scope of every span this crate starts. The exporter drops any other.
pub const SCOPE: &str = "flanforge.explicit";

/// A unit of work worth a span. The list is closed: a span is named by one of these and by
/// nothing a request, a profile or a guest supplies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Interrupted allocations, warm images and hot guests reconciled at start.
    Recovery,
    /// The daemon database brought up to date at start.
    StartupMigrations,
    /// Base images under the image directory imported at start.
    ImageImport,
    /// One allocation from admission to its terminal state, and its steps.
    Allocation,
    Admission,
    AllocationCancel,
    WarmSelection,
    /// A pooled hot guest made ready for, or released by, an allocation.
    HotReady,
    HotRelease,
    /// The guest cloned or overlaid from its source and booted.
    GuestPrepare,
    RunnerRegistration,
    JobWait,
    JobRun,
    /// A finished guest kept as the profile's next warm image.
    WarmCapture,
    Cleanup,
    /// The periodic sweep of orphaned machines, images and tombstones.
    WorkerSweep,
    /// A changed live config read and applied without a restart.
    WorkerConfigReload,
    /// One pass of the managed config reconcile.
    WorkerManagedConfig,
    /// Hot guests drained after a reload resized or repointed their profile.
    WorkerHotDrain,
    /// Forgejo's version, job API and served repositories checked at start.
    WorkerForgejoReadiness,
    /// Running allocations torn down for a stop.
    DaemonShutdown,
    /// Self-update: one release verified and selected, then downloaded, checked and staged.
    UpdateCheck,
    UpdateStage,
    /// Outbound calls to Forgejo's API and runner protocol.
    ForgejoRequest,
    ForgejoRegister,
    /// Outbound calls to an `OpenID` provider: the allocation verifier's key set and the web
    /// UI's sign-in.
    OidcJwks,
    OidcDiscovery,
    OidcToken,
    /// One release artifact downloaded for self-update.
    ReleaseFetch,
    /// One `tart` command.
    TartCommand,
    /// One request to the libvirt helper process.
    LibvirtHelper,
    /// One `qemu-img` inspection of a base image.
    ImageInspect,
    /// One command, process start or file install in a guest.
    GuestCommand,
    GuestSpawn,
    GuestInstall,
    /// A host tool an update runs before it trusts a staged binary: `codesign`, or the
    /// staged binary's own `--version`.
    HostCodesign,
    HostVersionProbe,
}

impl Operation {
    pub const ALL: [Self; 37] = [
        Self::Recovery,
        Self::StartupMigrations,
        Self::ImageImport,
        Self::Allocation,
        Self::Admission,
        Self::AllocationCancel,
        Self::WarmSelection,
        Self::HotReady,
        Self::HotRelease,
        Self::GuestPrepare,
        Self::RunnerRegistration,
        Self::JobWait,
        Self::JobRun,
        Self::WarmCapture,
        Self::Cleanup,
        Self::WorkerSweep,
        Self::WorkerConfigReload,
        Self::WorkerManagedConfig,
        Self::WorkerHotDrain,
        Self::WorkerForgejoReadiness,
        Self::DaemonShutdown,
        Self::UpdateCheck,
        Self::UpdateStage,
        Self::ForgejoRequest,
        Self::ForgejoRegister,
        Self::OidcJwks,
        Self::OidcDiscovery,
        Self::OidcToken,
        Self::ReleaseFetch,
        Self::TartCommand,
        Self::LibvirtHelper,
        Self::ImageInspect,
        Self::GuestCommand,
        Self::GuestSpawn,
        Self::GuestInstall,
        Self::HostCodesign,
        Self::HostVersionProbe,
    ];

    /// The span's name, and the `op` field of the lines logged inside it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Recovery => "startup.recovery",
            Self::StartupMigrations => "startup.migrations",
            Self::ImageImport => "startup.image_import",
            Self::Allocation => "allocation.lifecycle",
            Self::Admission => "allocation.admission",
            Self::AllocationCancel => "allocation.cancel",
            Self::WarmSelection => "warm.select",
            Self::HotReady => "hot.ready",
            Self::HotRelease => "hot.release",
            Self::GuestPrepare => "guest.prepare",
            Self::RunnerRegistration => "runner.register",
            Self::JobWait => "job.wait",
            Self::JobRun => "job.run",
            Self::WarmCapture => "warm.capture",
            Self::Cleanup => "allocation.cleanup",
            Self::WorkerSweep => "worker.sweep",
            Self::WorkerConfigReload => "worker.config_reload",
            Self::WorkerManagedConfig => "worker.managed_config",
            Self::WorkerHotDrain => "worker.hot_drain",
            Self::WorkerForgejoReadiness => "worker.forgejo_readiness",
            Self::DaemonShutdown => "daemon.shutdown",
            Self::UpdateCheck => "update.check",
            Self::UpdateStage => "update.stage",
            Self::ForgejoRequest => "forgejo.request",
            Self::ForgejoRegister => "forgejo.register",
            Self::OidcJwks => "oidc.jwks",
            Self::OidcDiscovery => "oidc.discovery",
            Self::OidcToken => "oidc.token",
            Self::ReleaseFetch => "release.fetch",
            Self::TartCommand => "tart.command",
            Self::LibvirtHelper => "libvirt.helper",
            Self::ImageInspect => "qemu_img.inspect",
            Self::GuestCommand => "guest.command",
            Self::GuestSpawn => "guest.spawn",
            Self::GuestInstall => "guest.install",
            Self::HostCodesign => "host.codesign",
            Self::HostVersionProbe => "host.version_probe",
        }
    }

    /// Whether a span name is one of the vocabulary's.
    #[must_use]
    pub fn is_name(name: &str) -> bool {
        Self::ALL.iter().any(|operation| operation.name() == name)
    }

    /// The kind of service the unit calls, for one that leaves the process.
    #[must_use]
    pub fn destination(self) -> Option<&'static str> {
        match self {
            Self::ForgejoRequest | Self::ForgejoRegister => Some("forgejo"),
            Self::OidcJwks | Self::OidcDiscovery | Self::OidcToken => Some("openid"),
            Self::ReleaseFetch => Some("release"),
            Self::TartCommand | Self::LibvirtHelper | Self::ImageInspect => Some("hypervisor"),
            Self::GuestCommand | Self::GuestSpawn | Self::GuestInstall => Some("guest"),
            Self::HostCodesign | Self::HostVersionProbe => Some("host"),
            _ => None,
        }
    }

    /// Whether an outbound call answered with `status` was answered as asked. A Forgejo read may
    /// find nothing (404): an absent branch or a finished run is an answer its caller expects.
    #[must_use]
    pub fn is_answer(self, status: u16) -> bool {
        (200..300).contains(&status) || (self == Self::ForgejoRequest && status == 404)
    }

    /// Whether the unit leaves the process: its span is a client's.
    pub(crate) fn is_outbound(self) -> bool {
        self.destination().is_some()
    }
}

/// Every kind of destination an outbound unit may name.
pub const DESTINATIONS: [&str; 6] = [
    "forgejo",
    "openid",
    "release",
    "hypervisor",
    "guest",
    "host",
];
