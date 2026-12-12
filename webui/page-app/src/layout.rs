//! The layout every page renders inside: navbar on top, content below, and
//! the auth guard that keeps a private deployment from flashing state.

use dioxus::prelude::*;
use flanforge_webui_provider_session::{SessionState, use_session};

use crate::navbar::Navbar;

// The layout body for the app's route enum `R`; `app` wraps it in the
// component its `#[layout]` names, so this crate never depends on the routes.
#[expect(
    clippy::missing_errors_doc,
    reason = "Element is a render result dioxus handles"
)]
pub fn use_app_layout<R: Routable + PartialEq>() -> Element {
    let session = use_session();
    let nav = use_navigator();
    let route = use_route::<R>();

    // Anonymous on a private deployment: everything routes to login. The
    // guard is convenience only — the server enforces every tier itself.
    use_effect(use_reactive!(|route| {
        let must_login = session
            .meta()
            .is_some_and(|meta| meta.user.is_none() && !meta.public_read_only);
        if must_login && route.to_string() != "/login" {
            nav.replace("/login");
        }
    }));

    let bootstrap_error = match &*session.state.read() {
        SessionState::Error(error) => Some(error.clone()),
        _ => None,
    };

    rsx! {
        Navbar {}
        main { class: "content",
            if let Some(error) = bootstrap_error {
                div { class: "card error-banner banner-row",
                    span { "Could not reach the daemon: {error}" }
                    button { class: "btn btn-sm", onclick: move |_| session.refresh(), "Retry" }
                }
            }
            Outlet::<R> {}
        }
    }
}
