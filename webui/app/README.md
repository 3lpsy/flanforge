# flanforge-webui-app

The Dioxus single-page app `flanforged` serves under `/ui`: the entry point,
the session provider mounted above the router, and the route map. The bin
target keeps the name `flanforge-webui`, which names the bundle's files.

- Routes (`routes.rs`), all inside the `page-app` layout: `/` home,
  `/allocations` and `/allocations/:id`, `/hot`, `/warm`, `/events`, `/logs`,
  `/config` with its profile and section editors, `/users` and
  `/users/create`, and `/login`. The not-found catch-all renders outside it.
  The server answers any extensionless `/ui` path with `index.html`, so every
  route deep-links.
- The route map lives here, not in a `routes` crate, because the daemon's
  `crates/webui-routes` already holds the package name
  `flanforge-webui-routes`. Screens link by path, so no screen depends on it.
- `assets/` holds the stylesheet, favicon and `bootstrap.js`.
