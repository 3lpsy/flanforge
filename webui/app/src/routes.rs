//! Client-side route map. Server-side, any extensionless /ui path serves
//! index.html, so every route here deep-links.

use dioxus::prelude::*;
use flanforge_webui_page_not_found::NotFound;
use flanforge_webui_view_allocation::AllocationPage;
use flanforge_webui_view_allocations::Allocations;
use flanforge_webui_view_config::{ConfigPage, ProfileEdit, ProfileNew, SectionEdit};
use flanforge_webui_view_events::Events;
use flanforge_webui_view_home::Home;
use flanforge_webui_view_hot::Hot;
use flanforge_webui_view_login::Login;
use flanforge_webui_view_logs::Logs;
use flanforge_webui_view_users::{Users, UsersCreate};
use flanforge_webui_view_warm::Warm;

/// The app page instantiated for [`Route`]: navbar, auth guard and outlet.
#[component]
fn Shell() -> Element {
    flanforge_webui_page_app::use_app_layout::<Route>()
}

#[derive(Routable, Clone, PartialEq)]
pub enum Route {
    #[layout(Shell)]
    #[route("/")]
    Home {},
    #[route("/allocations")]
    Allocations {},
    #[route("/allocations/:id")]
    AllocationPage { id: String },
    #[route("/hot")]
    Hot {},
    #[route("/warm")]
    Warm {},
    #[route("/events")]
    Events {},
    #[route("/logs")]
    Logs {},
    #[route("/config")]
    ConfigPage {},
    #[route("/config/profile/new")]
    ProfileNew {},
    #[route("/config/profile/:name/edit")]
    ProfileEdit { name: String },
    #[route("/config/:section/edit")]
    SectionEdit { section: String },
    #[route("/users")]
    Users {},
    #[route("/users/create")]
    UsersCreate {},
    #[route("/login")]
    Login {},
    #[end_layout]
    #[route("/:..segments")]
    NotFound { segments: Vec<String> },
}
