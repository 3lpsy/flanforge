# flanforge-webui-component-warm-images

The warm-image table the dashboard and the Warm screen share. wasm only.

- Searchable, sortable and paged rows with each image's generation, state and
  flags.
- The per-profile Reap Oldest and Reap All menu for signed-in users, through
  `POST /api/v1/warm-images/{profile}/reap`, and the outcome banner that
  reports deleted and kept generations separately.
- Hands the refreshed rows back through `on_changed`, so the screen that owns
  them stays the one source of truth.
