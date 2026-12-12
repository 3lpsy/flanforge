use dioxus::prelude::*;
use flanforge_webui_provider_api::use_api;
use flanforge_webui_provider_session::use_session;

#[component]
pub fn Navbar() -> Element {
    let api = use_api();
    let session = use_session();
    let nav = use_navigator();
    let is_signed_in = session.is_signed_in();
    let can_read = is_signed_in || session.is_public();
    let username = session
        .meta()
        .and_then(|meta| meta.user.map(|user| user.username));

    let logout = move |_| {
        let attempt = session.begin_auth_change();
        spawn(async move {
            let _ = api.client().logout().await;
            if !attempt.finish() {
                return;
            }
            session.refresh_now().await;
            nav.replace("/login");
        });
    };

    rsx! {
        // RUM names clicks by this literal, never by a link's label.
        nav { class: "navbar", "data-rum-action": "navbar",
            span { class: "brand", "flanforge" }
            if can_read {
                Link { class: "nav-link", to: "/", "Dashboard" }
                Link { class: "nav-link", to: "/allocations", "Allocations" }
                Link { class: "nav-link", to: "/hot", "Hot" }
                Link { class: "nav-link", to: "/warm", "Warm" }
                Link { class: "nav-link", to: "/events", "Events" }
            }
            if is_signed_in {
                Link { class: "nav-link", to: "/logs", "Logs" }
                Link { class: "nav-link", to: "/config", "Config" }
                Link { class: "nav-link", to: "/users", "Users" }
            }
            span { class: "spacer" }
            if let Some(username) = username {
                span { class: "muted", "{username}" }
                button { class: "btn btn-sm", onclick: logout, "Sign out" }
            } else {
                Link { class: "btn btn-sm", to: "/login", "Sign in" }
            }
        }
    }
}
