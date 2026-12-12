use dioxus::prelude::*;
use flanforge_webui_component_table::{Pager, SearchBox, Sort, SortableTh, page_slice};
use flanforge_webui_component_widgets::{ErrorState, StateBadge, human_time, now_secs};
use flanforge_webui_provider_api::{ApiClientError, use_api};
use flanforge_webui_provider_session::use_session;
use flanforge_wire::{WarmImageReapMode, WarmImageRetiredView, WarmImageView};

use crate::{
    actions::{ReapMenu, ReapOutcome},
    model::filtered,
};

#[component]
pub fn WarmImages(
    images: Vec<WarmImageView>,
    on_changed: EventHandler<Vec<WarmImageView>>,
) -> Element {
    let api = use_api();
    let session = use_session();
    let query = use_signal(String::new);
    let page = use_signal(|| 1_usize);
    let per_page = use_signal(|| 25_usize);
    let sort = use_signal(|| ("profile", true) as Sort);
    let mut pending = use_signal(|| None::<String>);
    let mut error = use_signal(|| None::<ApiClientError>);
    let mut outcome = use_signal(|| None::<(String, Vec<WarmImageRetiredView>)>);
    let rows = filtered(&images, &query(), sort());
    let shown = page_slice(&rows, page(), per_page());
    let now = now_secs();
    let reap = move |(profile, mode): (String, WarmImageReapMode)| {
        if pending.read().is_some() {
            return;
        }
        pending.set(Some(profile.clone()));
        error.set(None);
        outcome.set(None);
        spawn(async move {
            match api.client().reap_warm_images(&profile, mode).await {
                Ok(result) => {
                    outcome.set(Some((profile, result.retired)));
                    on_changed.call(result.images);
                }
                Err(failure) => {
                    if failure.is_unauthorized() {
                        session.refresh();
                    }
                    error.set(Some(failure));
                }
            }
            pending.set(None);
        });
    };
    rsx! {
        if let Some(failure) = error() {
            ErrorState { err: failure, what: "warm image reaping".to_owned() }
        }
        if let Some((profile, retired)) = outcome() {
            ReapOutcome { profile, retired }
        }
        if let Some(profile) = pending() {
            p { role: "status", class: "muted", "Reaping unused generations for {profile}…" }
        }
        div { class: "table-controls",
            SearchBox { query, page, placeholder: "Search warm images…" }
        }
        div { class: "table-wrap warm-images", "aria-busy": pending().is_some(),
            table { class: "table",
                thead { tr {
                    SortableTh { label: "profile", sort_key: "profile", sort }
                    SortableTh { label: "template", sort_key: "template", sort }
                    SortableTh { label: "generation", sort_key: "generation", sort }
                    SortableTh { label: "state", sort_key: "state", sort }
                    SortableTh { label: "produced", sort_key: "produced", sort }
                    th { "flags" }
                    th { class: "warm-actions", "actions" }
                } }
                tbody {
                    if shown.is_empty() {
                        tr { td { colspan: 7, class: "muted center",
                            if images.is_empty() { "No warm images. The backend may not support them, or no profile declares a warm template." }
                            else { "No warm images match." }
                        } }
                    }
                    for (index, image) in shown.into_iter().enumerate() {
                        tr { key: "{image.profile}",
                            td { "{image.profile}" }
                            td { class: "mono", "{image.warm_template}" }
                            td { "{image.generation}" }
                            td { StateBadge { state: image.state } }
                            td { class: "muted", "{human_time(i64::try_from(image.produced_at_unix).unwrap_or(0), now)}" }
                            td { class: "muted",
                                if !image.is_referenced { "unreferenced " }
                                if image.is_quarantined { "quarantined " }
                                if let Some(retained) = image.retained_generations { "retained {retained}" }
                            }
                            td { class: "warm-actions",
                                if session.is_signed_in() {
                                    ReapMenu { profile: image.profile, index, busy: pending().is_some(), on_reap: reap }
                                } else { span { class: "muted small", "Sign in to reap" } }
                            }
                        }
                    }
                }
            }
        }
        Pager { page, per_page, total_rows: rows.len(), noun: "warm images" }
        p { class: "small muted", "Reap Oldest checks only the oldest generation. Reap All includes the current generation. Generations in use are kept." }
    }
}
