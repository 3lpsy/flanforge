# flanforge-webui-rum

The browser telemetry bridge accepts only the identity and configuration adopted by the
application session owner. It loads the checksum-pinned OpenObserve browser SDK 0.4.3 after
runtime opt-in and signed-in consent. Public and internal builds carry the same neutral code.

- Owns the shared contract-v3 loader, its `rum_redact` credential redaction, SDK source pins and WASM bindings.
- Stops future collection before identity changes through the supported consent API.
- Correlates approved same-origin HTTPS API requests without identity baggage.
- Takes Rust errors from the frontend logging layer with their message, fields and kind.
- Runs loader and cached-fetch fixtures with `node --test webui/rum/tests/rum.test.mjs`.

`just cargo-ui-build` prepares the bundle under `webui/dist/vendor`. Previously buffered or in-flight
events cannot be recalled. Explicit Rust panics and browser runtime errors may both be reported.
