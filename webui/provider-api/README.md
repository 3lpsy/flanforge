# flanforge-webui-provider-api

Dioxus context providing the typed `/api/v1` client (`flanforge-apiclient`), plus browser-only SSE
and timeout helpers.

- `ApiProvider` / `use_api()`: mounts above the session provider and router in `webui/app` and
  exposes `ApiContext::client()`.
- `WebTransport`: wraps `flanforge_apiclient::HttpTransport::same_origin()`, clears the RUM user on
  401 responses, and reports server, transport, and decode failures through
  `flanforge-webui-logging`.
- `SseStream`: owns an `EventSource` and its closures so drop closes the stream cleanly.
- `sleep_ms`: awaitable browser timer for polling loops and log batching.

## Callers

- `flanforge-webui-app` mounts `ApiProvider`.
- `flanforge-webui-provider-session`, `flanforge-webui-page-app`,
  `flanforge-webui-component-warm-images`, and all `flanforge-webui-view-*` crates call `use_api()`.
