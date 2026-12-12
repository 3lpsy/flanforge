//! Warm images and explicit per-profile reclamation.
use dioxus::prelude::*;
use flanforge_webui_component_warm_images::WarmImages;
use flanforge_webui_component_widgets::{ErrorState, Loading};
use flanforge_webui_provider_api::{ApiClientError, use_api};
use flanforge_wire::WarmImageView;

#[component]
pub fn Warm() -> Element {
    let api = use_api();
    let mut images = use_signal(|| Option::<Result<Vec<WarmImageView>, ApiClientError>>::None);
    use_future(move || async move {
        images.set(Some(api.client().warm_images().await));
    });
    rsx! {
        h1 { "Warm images" }
        match images() {
            None => rsx! { Loading {} },
            Some(Err(error)) => rsx! { ErrorState { err: error, what: "warm images".to_owned() } },
            Some(Ok(all)) => rsx! {
                WarmImages { images: all, on_changed: move |rows| images.set(Some(Ok(rows))) }
            },
        }
    }
}
