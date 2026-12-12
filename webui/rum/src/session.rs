#[cfg(target_arch = "wasm32")]
use serde_json::Value;

#[cfg(target_arch = "wasm32")]
use crate::web;

/// Adopt only the session accepted by the existing auth generation guard, including unchanged successful polls.
pub fn apply_session(user: Option<i64>, rum: Option<&flanforge_wire::WebuiRum>) {
    #[cfg(target_arch = "wasm32")]
    if let Some((user, rum)) = user.filter(|id| *id > 0).zip(rum) {
        web::rum_set_user(&user.to_string());
        if let Ok(value) = serde_json::to_value(rum) {
            start(&value);
        }
    } else {
        clear_user();
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (user, rum);
}

#[cfg(target_arch = "wasm32")]
fn start(rum: &Value) {
    let revision = option_env!("FORGE_CI_SOURCE_REVISION")
        .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let options = serde_json::json!({"hash_routes":false,"long_lived":["/api/v1/logs/stream","/api/v1/events/stream","/api/v1/allocations/*/stream"],"trace_paths":["/api/v1/"],"error_paths":["/api/v1/status","/api/v1/allocations","/api/v1/allocations/history","/api/v1/allocations/*","/api/v1/config","/api/v1/users","/api/v1/users/*","/api/v1/hot","/api/v1/hot/*/retire","/api/v1/warm","/api/v1/warm-images/*/reap","/api/v1/reap"],"source_revision":revision});
    if let (Ok(config), Ok(options)) = (
        js_sys::JSON::parse(&rum.to_string()),
        js_sys::JSON::parse(&options.to_string()),
    ) {
        web::rum_start(config, "/ui/vendor/openobserve-rum.js", options);
    }
}

/// Deny future collection before an account/session transition; buffered data cannot be recalled.
pub fn clear_user() {
    #[cfg(target_arch = "wasm32")]
    web::rum_clear_user();
}
