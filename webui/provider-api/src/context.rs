use std::rc::Rc;

use dioxus::prelude::*;
use flanforge_apiclient::ApiClient;

use crate::transport::WebTransport;

/// Typed API client bound to the page's own origin and browser telemetry.
pub type WebApiClient = ApiClient<WebTransport>;

/// Provides the shared [`WebApiClient`] through Dioxus context.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ApiContext {
    client: Signal<Rc<WebApiClient>>,
}

impl ApiContext {
    pub(crate) fn new() -> Self {
        let client = ApiClient::new(WebTransport::same_origin());
        Self {
            client: Signal::new(Rc::new(client)),
        }
    }

    /// Returns the shared API client without subscribing the caller to signal updates.
    #[must_use]
    pub fn client(&self) -> Rc<WebApiClient> {
        self.client.peek().clone()
    }
}
