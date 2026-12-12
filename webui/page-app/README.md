# flanforge-webui-page-app

The layout every routed screen renders inside. wasm only.

- The navbar, the bootstrap error banner with its Retry button, and the
  routed outlet below them.
- The auth guard: on a private deployment an anonymous visitor is sent to
  `/login`. It is a convenience only; the server enforces every tier.
- `use_app_layout` is generic over the app's route enum, so this crate never
  depends on `app`, which instantiates it for its `#[layout]`.
