use flanforge_wire::{ConfigFieldView, ConfigView};
use serde_json::{Value, json};

const CONFIG_VERSION: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

pub fn config_view(with_profiles: bool) -> ConfigView {
    let profiles = if with_profiles {
        populated_profiles()
    } else {
        json!({})
    };
    let document = json!({
        "logging": { "level": "info" },
        "server": {
            "listen": "127.0.0.1:8080",
            "allow_privileged_profiles": true,
            "allow_nested_virtualization": false
        },
        "db": { "path": "/var/lib/flanforge/flanforge.db" },
        "webui": {
            "enabled": true,
            "public_read_only": false,
            "authdb": { "enabled": true },
            "rum": { "enabled": false }
        },
        "oidc": { "issuer": "https://oidc.example.invalid" },
        "forgejo": { "url": "https://git.example.invalid" },
        "runtime": { "backend": "libvirt", "max_running_vms": 8, "max_hot_vms": 4 },
        "guest": { "ssh_user": "runner" },
        "tailscale": { "control_url": "https://tailscale.example.invalid" },
        "profiles": profiles,
    });
    let mut effective = document.clone();
    if let Some(webui) = effective.get_mut("webui").and_then(Value::as_object_mut) {
        webui.insert("session_ttl_seconds".to_owned(), json!(43200));
    }
    if let Some(oidc) = effective.get_mut("oidc").and_then(Value::as_object_mut) {
        oidc.insert("scopes".to_owned(), json!(["openid", "profile"]));
    }

    ConfigView {
        effective,
        document,
        schema: schema_fields(),
        version: CONFIG_VERSION.to_owned(),
        restart_pending: Vec::new(),
        generation: if with_profiles { 3 } else { 1 },
        writable: true,
        managed_profiles: if with_profiles {
            vec!["managed-ci".to_owned()]
        } else {
            Vec::new()
        },
        retiring_profiles: if with_profiles {
            vec!["legacy-ci".to_owned()]
        } else {
            Vec::new()
        },
    }
}

pub fn readonly_config_view() -> ConfigView {
    let mut view = config_view(true);
    view.writable = false;
    view.restart_pending = vec!["server.listen".to_owned(), "runtime.backend".to_owned()];
    view
}

fn populated_profiles() -> Value {
    json!({
        "linux-ci": {
            "repository": "acme/app",
            "template": "fedora-ci-base-v4",
            "runner_label": "flan-linux-ci",
            "job_name": "ci",
            "allowed_workflows": ["ci.yml"],
            "allowed_events": ["push", "pull_request"],
            "allowed_refs": ["refs/heads/main"],
            "cpu_count": 4,
            "memory_mb": 8192,
            "storage_mb": 40960,
            "boot_timeout_seconds": 300,
            "idle_timeout_seconds": 300,
            "job_timeout_seconds": 3600,
            "cleanup_timeout_seconds": 300,
            "require_protected_ref": true,
            "privileged": false,
            "nested_virtualization": false,
            "hot": {
                "enabled": true,
                "lanes": "protected",
                "max_idle": 2,
                "max_lifetime_seconds": 14400,
                "max_jobs": 20,
                "idle_ttl_seconds": 900
            }
        },
        "linux-cold": {
            "repository": "acme/tools",
            "template": "fedora-ci-base-v4",
            "runner_label": "flan-linux-cold",
            "job_name": "release",
            "allowed_workflows": ["release.yml"],
            "allowed_events": ["push"],
            "allowed_refs": ["refs/heads/release"],
            "cpu_count": 4,
            "memory_mb": 8192,
            "storage_mb": 40960,
            "boot_timeout_seconds": 300,
            "idle_timeout_seconds": 300,
            "job_timeout_seconds": 3600,
            "cleanup_timeout_seconds": 300,
            "require_protected_ref": true,
            "privileged": false,
            "nested_virtualization": false
        },
        "managed-ci": {
            "repository": "acme/sdk",
            "template": "fedora-heavy-base-v2",
            "runner_label": "flan-managed-ci",
            "job_name": "build",
            "allowed_workflows": ["build.yml"],
            "allowed_events": ["push"],
            "allowed_refs": ["refs/heads/main"],
            "cpu_count": 8,
            "memory_mb": 16384,
            "storage_mb": 81920,
            "boot_timeout_seconds": 300,
            "idle_timeout_seconds": 300,
            "job_timeout_seconds": 3600,
            "cleanup_timeout_seconds": 300,
            "require_protected_ref": true
        },
        "legacy-ci": {
            "repository": "acme/legacy",
            "template": "fedora-ci-base-v4",
            "runner_label": "flan-legacy-ci",
            "job_name": "test",
            "allowed_workflows": ["test.yml"],
            "allowed_events": ["push"],
            "allowed_refs": ["refs/heads/main"],
            "cpu_count": 2,
            "memory_mb": 4096,
            "storage_mb": 20480,
            "boot_timeout_seconds": 300,
            "idle_timeout_seconds": 300,
            "job_timeout_seconds": 1800,
            "cleanup_timeout_seconds": 300,
            "require_protected_ref": false
        }
    })
}

fn schema_fields() -> Vec<ConfigFieldView> {
    let rows = [
        ("logging.level", "string", true, false),
        ("server.listen", "string", false, true),
        ("server.allow_privileged_profiles", "bool", false, false),
        ("server.allow_nested_virtualization", "bool", false, false),
        ("db.path", "string", false, false),
        ("webui.enabled", "bool", true, false),
        ("webui.public_read_only", "bool", true, false),
        ("webui.session_ttl_seconds", "integer", false, false),
        ("webui.listen", "optional_string", false, true),
        ("webui.authdb.enabled", "bool", false, false),
        ("webui.rum.enabled", "bool", false, false),
        ("oidc.issuer", "optional_string", false, true),
        ("oidc.scopes", "string_array", true, false),
        ("oidc.client_id", "optional_string", false, false),
        ("forgejo.url", "string", false, true),
        ("runtime.backend", "backend", false, false),
        ("runtime.max_running_vms", "integer", true, false),
        ("runtime.max_hot_vms", "integer", true, false),
        ("guest.ssh_user", "string", true, false),
        ("tailscale.control_url", "optional_string", false, true),
        ("profiles.*.repository", "string", true, false),
        ("profiles.*.template", "string", true, false),
        ("profiles.*.runner_label", "string", true, false),
        ("profiles.*.job_name", "string", true, false),
        ("profiles.*.allowed_workflows", "string_array", true, false),
        ("profiles.*.allowed_events", "string_array", true, false),
        ("profiles.*.allowed_refs", "string_array", true, false),
        ("profiles.*.cpu_count", "integer", true, false),
        ("profiles.*.memory_mb", "integer", true, false),
        ("profiles.*.storage_mb", "integer", true, false),
        ("profiles.*.require_protected_ref", "bool", true, false),
        ("profiles.*.privileged", "bool", true, false),
        ("profiles.*.nested_virtualization", "bool", true, false),
        ("profiles.*.hot.enabled", "bool", true, false),
        ("profiles.*.hot.lanes", "string", true, false),
        ("profiles.*.hot.max_idle", "integer", true, false),
        (
            "profiles.*.hot.max_lifetime_seconds",
            "integer",
            true,
            false,
        ),
        ("profiles.*.hot.max_jobs", "integer", true, false),
        ("profiles.*.hot.idle_ttl_seconds", "integer", true, false),
    ];
    rows.into_iter()
        .map(|(path, kind, editable, managed)| ConfigFieldView {
            path: path.to_owned(),
            kind: kind.to_owned(),
            editable,
            managed,
        })
        .collect()
}
