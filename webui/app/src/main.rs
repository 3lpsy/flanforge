//! flanforge web UI — a pure SPA served under /ui by flanforged.

mod routes;

use std::rc::Rc;

use dioxus::prelude::*;
use flanforge_webui_provider_api::ApiProvider;
use flanforge_webui_provider_session::SessionProvider;

use crate::routes::Route;

fn main() {
    flanforge_webui_logging::init();
    // The app lives under /ui; the explicit history prefix makes the router
    // strip it on match and Link re-add it on navigation.
    let history = Rc::new(dioxus::web::WebHistory::new(Some("/ui".into()), true));
    dioxus::LaunchBuilder::web()
        .with_cfg(dioxus::web::Config::new().history(history))
        .launch(app);
}

fn app() -> Element {
    flanforge_webui_logging::ensure_panic_hook();
    rsx! {
        ApiProvider {
            SessionProvider {
                Router::<Route> {}
            }
        }
    }
}
