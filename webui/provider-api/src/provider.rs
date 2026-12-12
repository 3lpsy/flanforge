use dioxus::prelude::*;

use crate::context::ApiContext;

/// Mounts the shared [`ApiContext`] above the session provider and router.
#[component]
pub fn ApiProvider(children: Element) -> Element {
    use_context_provider(ApiContext::new);
    rsx! {
        {children}
    }
}

/// Reads the shared [`ApiContext`] from an ancestor [`ApiProvider`].
#[must_use]
pub fn use_api() -> ApiContext {
    use_context::<ApiContext>()
}
