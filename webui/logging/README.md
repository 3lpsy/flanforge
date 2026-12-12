# Browser logging

The application initializes this crate before Dioxus. One subscriber writes local console logs
and forwards each ERROR event's message, fields and callsite to the runtime-gated browser RUM
bridge, which redacts credentials before sending. An `error_kind` field names the kind. The panic
hook preserves local diagnostics and reports the panic's message; an uncaught Wasm abort may also
create an independent SDK runtime error. Session replay stays off.
