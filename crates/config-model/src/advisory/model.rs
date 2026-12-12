/// A configuration choice that is risky but the operator's to make. Advisories
/// never fail a load: the daemon logs them at startup and on every reload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConfigAdvisory {
    PrivilegedHotUnsupported {
        profile: String,
    },
    HotOccupiesEveryRunningSlot {
        max_hot_vms: u8,
        max_running_vms: u8,
    },
    HotDisabledByGlobalCap {
        profile: String,
    },
    HotLaneAdmitsForkEvent {
        profile: String,
        event: String,
    },
    HotLaneAdmitsNothing {
        profile: String,
    },
    HotIdlePoolEmpty {
        profile: String,
    },
    HotJobBudgetEmpty {
        profile: String,
    },
    HotIdleExceedsGlobalCap {
        profile: String,
        max_idle: u8,
        max_hot_vms: u8,
    },
    HotLifetimeBelowJobTimeout {
        profile: String,
        max_lifetime_seconds: u64,
        job_timeout_seconds: u64,
    },
    HotSimulatorStateRetained {
        profile: String,
    },
    PrivilegedTartSharedNetwork {
        profile: String,
    },
    TartHostKeyAnchorUnused,
    TartHostKeyUnverified,
    WebuiNoAuthSource,
    WebuiOidcAdmitsNobody,
    WebuiPublicReadOnlyOffLoopback {
        listen: String,
    },
}

impl ConfigAdvisory {
    /// One line, safe to log. The daemon adds no context of its own.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::PrivilegedHotUnsupported { profile } => format!(
                "profile {profile} enables hot for privileged jobs: the recycle helper resets only the ordinary account, so jobs use disposable guests"
            ),
            Self::HotOccupiesEveryRunningSlot {
                max_hot_vms,
                max_running_vms,
            } => format!(
                "runtime.max_hot_vms {max_hot_vms} equals runtime.max_running_vms \
                 {max_running_vms}: a full hot pool leaves no slot for a cold allocation"
            ),
            Self::HotDisabledByGlobalCap { profile } => format!(
                "profile {profile} enables hot while runtime.max_hot_vms is 0, the global kill \
                 switch: no hot machine will be provisioned"
            ),
            Self::HotLaneAdmitsForkEvent { profile, event } => format!(
                "profile {profile} sets hot.lanes = \"any\" and allows {event}: a fork-triggered \
                 job can inherit a machine a protected build ran on"
            ),
            Self::HotLaneAdmitsNothing { profile } => format!(
                "profile {profile} enables hot with hot.lanes = \"none\", which admits no lane"
            ),
            Self::HotIdlePoolEmpty { profile } => format!(
                "profile {profile} enables hot with hot.max_idle = 0, so no machine is kept for a \
                 second request"
            ),
            Self::HotJobBudgetEmpty { profile } => format!(
                "profile {profile} enables hot with hot.max_jobs = 0, so every machine drains \
                 before it serves a job"
            ),
            Self::HotIdleExceedsGlobalCap {
                profile,
                max_idle,
                max_hot_vms,
            } => format!(
                "profile {profile} sets hot.max_idle {max_idle} above runtime.max_hot_vms \
                 {max_hot_vms}: the global cap wins, so the per-lane ceiling is unreachable"
            ),
            Self::HotLifetimeBelowJobTimeout {
                profile,
                max_lifetime_seconds,
                job_timeout_seconds,
            } => format!(
                "profile {profile} sets hot.max_lifetime_seconds {max_lifetime_seconds} below its \
                 job_timeout_seconds {job_timeout_seconds}: a machine can be drained mid-job"
            ),
            Self::HotSimulatorStateRetained { profile } => format!(
                "profile {profile} sets hot.simulator_reset = \"none\": a job sees the previous \
                 job's app containers"
            ),
            Self::PrivilegedTartSharedNetwork { profile } => format!(
                "profile {profile} is privileged on Tart's shared network: its root can reach \
                 every other guest on the host; set network = \"softnet\""
            ),
            Self::TartHostKeyAnchorUnused => "guest.ssh.known_hosts_file and \
                                              guest.ssh.host_key_alias are unused on Tart: each \
                                              machine's host key is generated and pinned by the \
                                              daemon; remove them"
                .to_owned(),
            Self::TartHostKeyUnverified => "guest.ssh.verify_host_key is false: no Tart guest's \
                                            host key is pinned, so an on-path attacker can \
                                            impersonate a guest"
                .to_owned(),
            Self::WebuiNoAuthSource => "webui is enabled with webui.authdb and webui.oidc both \
                                        disabled: nobody can sign in"
                .to_owned(),
            Self::WebuiOidcAdmitsNobody => "webui.oidc is enabled with empty allowed_subjects and \
                                           allowed_groups: every OIDC sign-in is refused"
                .to_owned(),
            Self::WebuiPublicReadOnlyOffLoopback { listen } => format!(
                "webui.public_read_only exposes daemon state to anyone who can reach {listen}"
            ),
        }
    }
}
