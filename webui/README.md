# Web UI

The Dioxus single-page app `flanforged` serves at `/ui`. It is compiled to
wasm, written into `webui/dist/`, and embedded into the daemon at build time;
a UI-less checkout still builds, and `/ui` then answers 503.

## Crates

Each crate has one role, named by its prefix:

- `app`: the bin. Mounts `ApiProvider`, `SessionProvider`, and the router; owns the routes.
- `page-*`: a page that owns the viewport. `page-app` is the layout (navbar,
  auth guard, outlet) every routed screen renders in; `page-not-found` renders
  outside it.
- `view-*`: one routed screen or screen family inside `page-app`: `home`,
  `allocations`, `allocation`, `hot`, `warm`, `events`, `logs`, `config`,
  `users` and `login`. Views link by path string, so none depends on `app`.
- `component-*`: pieces more than one view uses: `table` (search, sort, filter,
  pager), `widgets` (state widgets and formatting) and `warm-images` (the table
  and reap menu the dashboard and Warm screen share). A piece moves here when a
  second view needs it.
- `provider-api`: Dioxus context exposing the typed `flanforge-apiclient` over `WebTransport`, plus
  browser SSE and timeout helpers.
- `provider-session`: the bootstrap-session context every screen reads.
- `logging`: browser console logging and the panic hook.
- `rum`: browser RUM, off unless the server's runtime config enables it.

## Building

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version <Cargo.lock's wasm-bindgen>
just cargo-ui-build           # wasm build + bindgen + static files -> webui/dist/
just cargo-ui-build-preview   # fast incremental preview bundle -> dist-preview/ (no RUM SDK)
```

Rebuild the daemon afterwards to refresh the embed. For iteration,
`just cargo-ui-dev` runs the daemon with `webui.dev_dist_dir` pointing at
`webui/dist/`, so assets are read from disk and the daemon is not relinked.
`just cargo-ui-check` and `just cargo-ui-clippy` cover the wasm targets.

The UI talks only to `/api/v1`; authentication, tiers, and serving live in
`crates/webui-routes`.

Backend deletion and authorization tests live in the native suite.

Warm-image actions use `POST /api/v1/warm-images/{profile}/reap` with
`{"mode":"oldest"}` or `{"mode":"all"}`. The existing `POST /api/v1/reap`
remains the combined VM and image maintenance sweep.
