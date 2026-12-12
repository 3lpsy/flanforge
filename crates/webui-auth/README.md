# flanforge-webui-auth

Credential mechanics for web UI sign-in. Nothing here decides who may sign in
or which routes need a session; `flanforge-handlers` and
`flanforge-webui-routes` do.

- Passwords: argon2id PHC hashing. Verification runs off the async workers,
  and `verify_password_or_dummy` spends the same time on a missing account.
- `LoginThrottle` charges every attempt to the account before its verify
  runs, so concurrent guesses cannot outrun the budget. A success clears it.
- Sessions: `mint_session_token` returns a random token for the cookie and its
  SHA-256 hash, the only form the database stores. Cookies are `HttpOnly` and
  `SameSite=Strict`.
- `oidc`: an authorization-code relying party with PKCE (S256), single-use
  state bound to a `SameSite=Lax` cookie, a nonce bound into the id token,
  RS256 verification and bounded discovery and JWKS fetches. It returns the
  verified subject and the group or role names under the configured claim.
