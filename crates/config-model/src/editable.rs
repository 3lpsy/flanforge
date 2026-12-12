/// Dotted keys the web UI may write. Deny-by-default: everything else —
/// backends, endpoints, `[db]`, `[oidc]`, `[webui.oidc]`, `[webui.authdb]`,
/// `server.listen`, guest SSH paths and the Tailscale key, login server and
/// arguments — stays host-operator-only.
const UI_EDITABLE_FIXED: &[&str] = &[
    "forgejo.http_timeout_seconds",
    "guest.channel",
    "guest.forgejo_runner_path",
    "logging.level",
    "runtime.max_hot_vms",
    "runtime.max_running_vms",
    "runtime.poll_seconds",
    "server.allocation_wait_seconds",
    "server.request_body_limit_bytes",
    "server.shutdown_grace_seconds",
    // Joining uses only the host-set key file and login server.
    "tailscale.enabled",
    "tailscale.hostname",
    // One way from the UI: turning it off removes the UI. The file on the host
    // or the provisioning API, both host-operator authority, turn it back on.
    "webui.enabled",
];

/// Whole tables the web UI may write into, at any depth.
const UI_EDITABLE_PREFIXES: &[&str] = &["profiles"];

/// Whether the web UI may write this dotted key.
#[must_use]
pub fn is_ui_editable(segments: &[&str]) -> bool {
    if segments
        .first()
        .is_some_and(|root| UI_EDITABLE_PREFIXES.contains(root))
    {
        return segments.len() >= 2;
    }
    UI_EDITABLE_FIXED.contains(&segments.join(".").as_str())
}

/// The fixed keys, for the drift test against the typed overlay schema.
#[must_use]
pub fn ui_editable_fixed_keys() -> &'static [&'static str] {
    UI_EDITABLE_FIXED
}
