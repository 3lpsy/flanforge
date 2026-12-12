use super::super::{Config, HotConfig, NetworkMode, Profile, RuntimeBackendKind, SimulatorReset};
use super::ConfigAdvisory;
use crate::{FORK_EVENTS, HotLanePolicy};

impl Config {
    /// Risky-but-permitted choices, in a stable order. Never a refusal.
    #[must_use]
    pub fn advisories(&self) -> Vec<ConfigAdvisory> {
        let mut advisories = Vec::new();
        let runtime = &self.runtime;
        if runtime.max_hot_vms >= 1 && runtime.max_hot_vms == runtime.max_running_vms {
            advisories.push(ConfigAdvisory::HotOccupiesEveryRunningSlot {
                max_hot_vms: runtime.max_hot_vms,
                max_running_vms: runtime.max_running_vms,
            });
        }
        for (name, profile) in &self.profiles {
            let Some(hot) = &profile.hot else { continue };
            if !hot.enabled {
                continue;
            }
            advisories.extend(profile_advisories(
                name.as_str(),
                profile,
                hot,
                runtime.max_hot_vms,
            ));
        }
        if self.runtime.backend_kind() == RuntimeBackendKind::Tart {
            advisories.extend(
                self.profiles
                    .iter()
                    .filter(|(_, profile)| {
                        profile.privileged && profile.network != NetworkMode::Softnet
                    })
                    .map(|(name, _)| ConfigAdvisory::PrivilegedTartSharedNetwork {
                        profile: name.as_str().to_owned(),
                    }),
            );
            advisories.extend(self.tart_host_key_advisories());
        }
        advisories.extend(self.webui_advisories());
        advisories
    }

    fn tart_host_key_advisories(&self) -> Vec<ConfigAdvisory> {
        let Some(ssh) = &self.guest.ssh else {
            return Vec::new();
        };
        let mut advisories = Vec::new();
        if ssh.known_hosts_file.is_some() || ssh.host_key_alias.is_some() {
            advisories.push(ConfigAdvisory::TartHostKeyAnchorUnused);
        }
        if !ssh.verify_host_key {
            advisories.push(ConfigAdvisory::TartHostKeyUnverified);
        }
        advisories
    }

    fn webui_advisories(&self) -> Vec<ConfigAdvisory> {
        let webui = &self.webui;
        if !webui.enabled {
            return Vec::new();
        }
        let mut advisories = Vec::new();
        if !webui.authdb.enabled && !webui.oidc.enabled {
            advisories.push(ConfigAdvisory::WebuiNoAuthSource);
        }
        if webui.oidc.enabled && !webui.oidc.is_admitting_anyone() {
            advisories.push(ConfigAdvisory::WebuiOidcAdmitsNobody);
        }
        if webui.public_read_only && !self.server.listen.ip().is_loopback() {
            advisories.push(ConfigAdvisory::WebuiPublicReadOnlyOffLoopback {
                listen: self.server.listen.to_string(),
            });
        }
        advisories
    }
}

fn profile_advisories(
    name: &str,
    profile: &Profile,
    hot: &HotConfig,
    max_hot_vms: u8,
) -> Vec<ConfigAdvisory> {
    let mut advisories = Vec::new();
    if profile.privileged {
        advisories.push(ConfigAdvisory::PrivilegedHotUnsupported {
            profile: name.to_owned(),
        });
    }
    if max_hot_vms == 0 {
        advisories.push(ConfigAdvisory::HotDisabledByGlobalCap {
            profile: name.to_owned(),
        });
    }
    if hot.lanes == HotLanePolicy::Any {
        advisories.extend(
            FORK_EVENTS
                .iter()
                .filter(|event| profile.allowed_events.contains(**event))
                .map(|event| ConfigAdvisory::HotLaneAdmitsForkEvent {
                    profile: name.to_owned(),
                    event: (*event).to_owned(),
                }),
        );
    }
    if hot.lanes == HotLanePolicy::None {
        advisories.push(ConfigAdvisory::HotLaneAdmitsNothing {
            profile: name.to_owned(),
        });
    }
    if hot.max_idle == 0 {
        advisories.push(ConfigAdvisory::HotIdlePoolEmpty {
            profile: name.to_owned(),
        });
    }
    if hot.max_jobs == 0 {
        advisories.push(ConfigAdvisory::HotJobBudgetEmpty {
            profile: name.to_owned(),
        });
    }
    // Precedence, stated once: `max_hot_vms` is a host fact and `max_idle` is
    // a per-lane ceiling, so the global cap always wins. A per-lane ceiling
    // above it is reachable only in arithmetic, never on the host.
    if u16::from(hot.max_idle) > u16::from(max_hot_vms) && max_hot_vms > 0 {
        advisories.push(ConfigAdvisory::HotIdleExceedsGlobalCap {
            profile: name.to_owned(),
            max_idle: hot.max_idle,
            max_hot_vms,
        });
    }
    if hot.max_lifetime_seconds < profile.job_timeout_seconds {
        advisories.push(ConfigAdvisory::HotLifetimeBelowJobTimeout {
            profile: name.to_owned(),
            max_lifetime_seconds: hot.max_lifetime_seconds,
            job_timeout_seconds: profile.job_timeout_seconds,
        });
    }
    if hot.simulator_reset == SimulatorReset::None {
        advisories.push(ConfigAdvisory::HotSimulatorStateRetained {
            profile: name.to_owned(),
        });
    }
    advisories
}
