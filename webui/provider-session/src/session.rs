//! The bootstrap-session context: one `GET /api/v1/meta` drives the navbar,
//! auth-aware widgets, and the login-page redirect.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use flanforge_webui_provider_api::{ApiContext, use_api};
use flanforge_wire::WebuiMeta;

use crate::session_gate::SessionGate;

#[derive(Debug, Clone, PartialEq)]
pub enum SessionState {
    Loading,
    // Boxed: the meta document dwarfs the other variants.
    Ready(Box<WebuiMeta>),
    Error(String),
}

#[derive(Clone, Copy, Debug)]
pub struct SessionCtx {
    pub state: Signal<SessionState>,
    gate: Signal<SessionGate>,
    api: ApiContext,
}

impl SessionCtx {
    /// The current meta document, if loaded.
    #[must_use]
    pub fn meta(&self) -> Option<WebuiMeta> {
        match &*self.state.read() {
            SessionState::Ready(meta) => Some((**meta).clone()),
            _ => None,
        }
    }

    /// Whether the caller is signed in.
    #[must_use]
    pub fn is_signed_in(&self) -> bool {
        self.meta().is_some_and(|meta| meta.user.is_some())
    }

    /// Whether anonymous state views are open.
    #[must_use]
    pub fn is_public(&self) -> bool {
        self.meta().is_some_and(|meta| meta.public_read_only)
    }

    /// Re-fetches meta (after logout, account edits). `spawn_forever`
    /// survives the caller unmounting, so the navbar never keeps stale state.
    pub fn refresh(&self) {
        let this = *self;
        spawn_forever(async move {
            this.refresh_now().await;
        });
    }

    /// Refreshes and *waits*. Login uses this before navigating, so route
    /// guards and the navbar see the new identity, not the stale meta.
    pub async fn refresh_now(&self) {
        let mut gate = self.gate;
        let Some(request) = gate.write().begin_refresh() else {
            return;
        };
        let result = self.api.client().meta().await;
        if !self.gate.peek().is_current_refresh(request) {
            return;
        }
        let mut state = self.state;
        match result {
            Ok(meta) => {
                // Stop the previous generation before a new identity or config can become visible.
                let changed = self
                    .meta()
                    .is_none_or(|old| old.user != meta.user || old.rum != meta.rum);
                if changed {
                    flanforge_webui_rum::clear_user();
                }
                flanforge_webui_rum::apply_session(
                    meta.user.as_ref().map(|user| user.id),
                    meta.rum.as_ref(),
                );
                state.set(SessionState::Ready(Box::new(meta)));
            }
            Err(error) => {
                flanforge_webui_rum::clear_user();
                state.set(SessionState::Error(error.to_string()));
            }
        }
    }

    /// Block older metadata responses for a full-page OIDC navigation.
    pub fn begin_redirect(&self) {
        flanforge_webui_rum::clear_user();
        let mut gate = self.gate;
        gate.write().begin_auth();
    }

    /// The session owner invalidates pending reads before any login/logout request begins.
    #[must_use]
    pub fn begin_auth_change(&self) -> AuthAttempt {
        flanforge_webui_rum::clear_user();
        let mut gate = self.gate;
        let generation = gate.write().begin_auth();
        AuthAttempt {
            gate: self.gate,
            generation,
        }
    }
}

#[derive(Debug)]
pub struct AuthAttempt {
    gate: Signal<SessionGate>,
    generation: u64,
}

impl AuthAttempt {
    #[must_use]
    pub fn finish(self) -> bool {
        self.gate
            .try_peek()
            .is_ok_and(|gate| gate.is_current_auth(self.generation))
    }
}

impl Drop for AuthAttempt {
    fn drop(&mut self) {
        if let Ok(mut gate) = self.gate.try_write() {
            gate.end_auth(self.generation);
        }
    }
}

/// Provides the context and kicks off the initial fetch. Call inside `ApiProvider`.
pub fn provide() {
    let api = use_api();
    let state = use_signal(|| SessionState::Loading);
    let gate = use_signal(SessionGate::default);
    let ctx = use_context_provider(|| SessionCtx { state, gate, api });
    use_drop(flanforge_webui_rum::clear_user);
    use_effect(move || ctx.refresh());
}

/// Mounts the bootstrap session context inside [`flanforge_webui_provider_api::ApiProvider`].
#[component]
pub fn SessionProvider(children: Element) -> Element {
    provide();
    rsx! {
        {children}
    }
}

#[must_use]
pub fn use_session() -> SessionCtx {
    use_context::<SessionCtx>()
}
