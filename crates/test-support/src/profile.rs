use std::collections::BTreeSet;

use flanforge_config_model::{HotConfig, HotLanePolicy, NetworkMode, Profile};
use flanforge_core::GuestSize;
use flanforge_identifiers::{ProfileName, RepositoryName, RunnerLabel, VmName};

#[must_use]
pub fn profile_name() -> ProfileName {
    ProfileName::new("project").unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

#[must_use]
pub fn profile() -> Profile {
    Profile {
        privileged: false,
        nested_virtualization: false,
        repository: RepositoryName::new("owner/project")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        template: VmName::new("flanforge-base")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        runner_label: RunnerLabel::new("macos-tart-project")
            .unwrap_or_else(|error| unreachable!("fixture: {error}")),
        job_name: "apple-build".into(),
        allowed_job_names: BTreeSet::new(),
        allowed_workflows: ["apple.yml".to_owned()].into(),
        allowed_events: ["push".to_owned()].into(),
        allowed_refs: ["refs/heads/main".to_owned()].into(),
        require_protected_ref: true,
        network: NetworkMode::Softnet,
        cpu_count: 4,
        memory_mb: 8_192,
        storage_mb: 40_960,
        boot_timeout_seconds: 30,
        idle_timeout_seconds: 30,
        job_timeout_seconds: 60,
        cleanup_timeout_seconds: 10,
        warm_template: None,
        regeneration_workflow: None,
        hot: None,
        reap: true,
    }
}

/// The fixture profile with hot reuse enabled on the recommended lane.
#[must_use]
pub fn hot_profile() -> Profile {
    Profile {
        hot: Some(HotConfig {
            enabled: true,
            lanes: HotLanePolicy::Protected,
            ..HotConfig::default()
        }),
        ..profile()
    }
}

/// The fixture profile with warm production declared.
#[must_use]
pub fn warm_profile() -> Profile {
    Profile {
        warm_template: Some(
            VmName::new("project-warm").unwrap_or_else(|error| unreachable!("fixture: {error}")),
        ),
        regeneration_workflow: Some("apple.yml".to_owned()),
        ..profile()
    }
}

/// Sizing that matches the fixture profile's ceiling.
#[must_use]
pub fn size() -> GuestSize {
    GuestSize {
        cpu_count: 4,
        memory_mb: 8_192,
        storage_mb: 40_960,
    }
}
