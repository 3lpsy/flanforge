# flanforge-apiclient

Typed HTTP client for `/api/v1`, built for both `wasm32-unknown-unknown` and native targets.

- `ApiClient<T: Transport>`: builds requests, percent-encodes path segments, decodes JSON
  responses, and reports failures through `Transport::report`.
- `Transport`: sends an `ApiRequest` and returns an `ApiResponse`; tests implement it in memory.
- `HttpTransport`: uses browser `fetch` (`credentials: same-origin`) on `wasm32` and `reqwest`
  natively, setting `accept: application/json` on every request and `content-type: application/json`
  plus `x-flanforge-webui: 1` on non-GET requests.
- `ApiClientError` and `ApiFailure`: map 401/403 and `WebuiErrorBody` responses and surface failure
  metadata to the caller's reporter.

## Callers

- `flanforge-webui-provider-api` wraps `HttpTransport::same_origin()` in `WebTransport` for browser
  telemetry and error reporting.
- `flanforge-webui-component-widgets` renders `ApiClientError`.
- Native unit tests exercise `ApiClient` over an in-memory `Transport`.
