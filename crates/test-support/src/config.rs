use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use flanforge_config_model::{Config, OidcConfig, ServerConfig};
use flanforge_identifiers::VmPrefix;
use url::Url;

use crate::{hot_profile, profile, profile_name, warm_profile};

/// A configuration whose single profile enables hot, with one pool slot.
#[must_use]
pub fn hot_config(state_dir: PathBuf) -> Arc<Config> {
    let mut config = (*config(state_dir)).clone();
    config.runtime.max_hot_vms = 1;
    config.profiles = BTreeMap::from([(profile_name(), hot_profile())]);
    Arc::new(config)
}

/// A configuration whose single profile declares warm production.
#[must_use]
pub fn warm_config(state_dir: PathBuf) -> Arc<Config> {
    let mut config = (*config(state_dir)).clone();
    if let Some(tart) = config.runtime.tart_mut() {
        tart.home = Some("/opt/flanforge/tart".into());
    }
    config.profiles = BTreeMap::from([(profile_name(), warm_profile())]);
    Arc::new(config)
}

#[must_use]
pub fn config(state_dir: PathBuf) -> Arc<Config> {
    let profile = profile();
    let name = profile_name();
    Arc::new(Config {
        telemetry: flanforge_config_model::Telemetry::default(),
        logging: flanforge_config_model::LoggingConfig::default(),
        server: ServerConfig::default(),
        db: flanforge_config_model::DbConfig::default(),
        webui: flanforge_config_model::WebuiConfig::default(),
        oidc: OidcConfig {
            issuer: Url::parse("https://git.example/api/actions")
                .unwrap_or_else(|error| unreachable!("fixture: {error}")),
            audience: "flanforged".into(),
            jwks_url: Url::parse("https://git.example/.well-known/jwks")
                .unwrap_or_else(|error| unreachable!("fixture: {error}")),
            jwks_cache_seconds: 300,
            clock_skew_seconds: 30,
        },
        forgejo: flanforge_config_model::ForgejoConfig {
            api_url: Url::parse("https://git.example/api/v1/")
                .unwrap_or_else(|error| unreachable!("fixture: {error}")),
            api_token_file: state_dir.join("api-token"),
            registration_tokens_file: None,
            http_timeout_seconds: 5,
        },
        runtime: flanforge_config_model::RuntimeConfig {
            state_dir,
            backend: flanforge_config_model::RuntimeBackendConfig::Tart(
                flanforge_config_model::TartConfig {
                    path: "/usr/local/bin/tart".into(),
                    home: None,
                    runner_host_path: Some("/opt/flanforge/forgejo-runner".into()),
                },
            ),
            ssh_path: "/usr/bin/ssh".into(),
            scp_path: "/usr/bin/scp".into(),
            vm_prefix: VmPrefix::new("ci-")
                .unwrap_or_else(|error| unreachable!("fixture: {error}")),
            max_running_vms: 2,
            max_hot_vms: 0,
            poll_seconds: 1,
            reap_interval_hours: 168,
            host_cpu_count: None,
            host_memory_mb: None,
            host_storage_mb: None,
        },
        guest: flanforge_config_model::GuestConfig {
            channel: flanforge_config_model::GuestChannelKind::Ssh,
            runner_user: "runner".into(),
            privileged_user: "prunner".into(),
            forgejo_runner_path: "/Users/runner/bin/forgejo-runner".into(),
            ssh: Some(flanforge_config_model::GuestSshConfig {
                identity_file: "/private/id".into(),
                privileged_identity_file: Some("/private/id".into()),
                known_hosts_file: Some("/private/known_hosts".into()),
                host_key_alias: Some("flanforge-guest".into()),
                connect_timeout_seconds: 5,
                verify_host_key: true,
            }),
        },
        tailscale: flanforge_config_model::TailscaleConfig::default(),
        updater: flanforge_config_model::UpdaterConfig::default(),
        profiles: BTreeMap::from([(name, profile)]),
        config_owned: flanforge_config_model::ConfigOwned::default(),
    })
}
