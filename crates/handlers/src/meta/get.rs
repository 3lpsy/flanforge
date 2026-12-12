use flanforge_config_model::WebuiRumConfig;
use flanforge_orm::SessionRecord;
use flanforge_wire::{WebuiMeta, WebuiRum, WebuiSessionUser};

use crate::WebuiServices;

/// The SPA's bootstrap document. Anonymous callers on a private deployment
/// get only what the login page needs — no version, no backend.
pub async fn handle(services: &WebuiServices, identity: Option<&SessionRecord>) -> WebuiMeta {
    let config = services.config.current();
    let webui = &config.webui;
    let is_visible = identity.is_some() || webui.public_read_only;
    // A count failure must not take the login page down with it; the hint is
    // best-effort and the form still works.
    let needs_bootstrap = webui.authdb.enabled
        && services.users.count().await.map_or_else(
            |error| {
                tracing::error!(%error, "cannot count webui users");
                false
            },
            |count| count == 0,
        );
    WebuiMeta {
        version: if is_visible {
            services.version.clone()
        } else {
            String::new()
        },
        backend: if is_visible {
            config.runtime.backend_kind().to_string()
        } else {
            String::new()
        },
        authdb_enabled: webui.authdb.enabled,
        oidc_enabled: webui.oidc.enabled,
        public_read_only: webui.public_read_only,
        needs_bootstrap,
        user: identity.map(|session| WebuiSessionUser {
            id: session.user.id,
            username: session.user.username.clone(),
            auth_source: session.user.auth_source.as_str().to_owned(),
        }),
        // An identity, not public read-only visibility: no token reaches a caller who has not signed in.
        rum: identity.and_then(|_| rum(&services.config.startup(), &services.version)),
    }
}

/// Restart-only, so the values in force at startup, matching the CSP built then.
fn rum(config: &flanforge_config_model::Config, version: &str) -> Option<WebuiRum> {
    let rum: &WebuiRumConfig = &config.webui.rum;
    rum.enabled.then(|| WebuiRum {
        tracing_enabled: config.telemetry.tracing.enabled,
        source_revision: option_env!("FORGE_CI_SOURCE_REVISION")
            .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase),
        site: rum.site.clone(),
        organization: rum.organization.clone(),
        client_token: rum.client_token.clone(),
        service: rum.service.clone(),
        env: rum.env.clone(),
        version: version.to_owned(),
        session_sample_rate: u8::try_from(rum.session_sample_rate).unwrap_or(100),
    })
}
