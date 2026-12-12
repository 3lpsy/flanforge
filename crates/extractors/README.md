# flanforge-extractors

Axum extractors for the web UI's `/api/v1` surface.

- `Body<T>` deserializes a JSON body and runs the DTO's `validator` rules
  inside extraction. Routes take it in place of `Json<T>`, so unvalidated
  input cannot reach a handler. Either failure is a 400 with a generic message.
- `Identity` reads the `WebuiIdentity` extension that
  `flanforge-webui-routes`' identity middleware attaches. A missing extension
  is a wiring bug: it logs an error and answers 401, never signed in.
- `RequireUser` is a signed-in caller or a 401 before the handler runs.
- `ResolvedSession` carries the session's account and the hash of the cookie
  that proved it, so "sign out my other sessions" can keep the current one.
- `error_response` is the one JSON error envelope; nothing here redirects.
