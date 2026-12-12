# flanforge-webui-view-login

Sign-in at `/login`. wasm only.

- The password form when the auth database is on, the SSO link when OIDC is,
  and the bootstrap hint when no account exists yet.
- Waits for the session refresh before navigating, so the guard and the
  navbar see the new identity.
