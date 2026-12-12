use dioxus::prelude::*;
use flanforge_wire::{WarmImageReapMode, WarmImageRetiredView};
use wasm_bindgen::JsCast;

#[component]
pub(super) fn ReapMenu(
    profile: String,
    index: usize,
    busy: bool,
    on_reap: EventHandler<(String, WarmImageReapMode)>,
) -> Element {
    let menu_id = format!("warm-actions-{index}");
    rsx! {
        button {
            class: "btn btn-sm warm-menu-trigger", r#type: "button", disabled: busy,
            "aria-label": "Actions for {profile}", "aria-haspopup": "menu",
            "popovertarget": "{menu_id}", style: "anchor-name: --warm-actions-{index}",
            svg { width: "18", height: "18", view_box: "0 0 24 24", fill: "currentColor", "aria-hidden": "true",
                circle { cx: "5", cy: "12", r: "2" }
                circle { cx: "12", cy: "12", r: "2" }
                circle { cx: "19", cy: "12", r: "2" }
            }
        }
        div { id: "{menu_id}", class: "warm-menu", role: "menu", "popover": "auto",
            "aria-label": "Warm image actions for {profile}", style: "position-anchor: --warm-actions-{index}",
            for (label, mode) in [("Reap Oldest", WarmImageReapMode::Oldest), ("Reap All", WarmImageReapMode::All)] {
                button { class: "btn btn-sm", r#type: "button", role: "menuitem", disabled: busy,
                    "popovertarget": "{menu_id}", "popovertargetaction": "hide",
                    onclick: {
                        let profile = profile.clone();
                        let menu_id = menu_id.clone();
                        move |event| {
                            event.prevent_default();
                            hide_menu(&menu_id);
                            on_reap.call((profile.clone(), mode));
                        }
                    },
                    "{label}"
                }
            }
        }
    }
}

#[component]
pub(super) fn ReapOutcome(profile: String, retired: Vec<WarmImageRetiredView>) -> Element {
    let (summary, is_warning) = super::model::outcome(&retired);
    rsx! {
        div { class: if is_warning { "card warn-banner" } else { "card ok-banner" }, role: "status",
            strong { "{profile}: {summary}" }
            if !retired.is_empty() {
                ul { class: "advisories",
                    for entry in retired {
                        li {
                            "Generation {entry.generation}: "
                            if entry.is_deleted { "deleted" } else { "kept" }
                            if !entry.reason.is_empty() { " ({entry.reason})" }
                        }
                    }
                }
            }
        }
    }
}

// Close before pending state disables the clicked button and cancels its native action.
fn hide_menu(id: &str) {
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.hide_popover();
    }
}
