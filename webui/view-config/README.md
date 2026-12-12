# flanforge-webui-view-config

The configuration screens. wasm only.

- `/config`: a read-only, schema-driven view of every supported key, set or
  not, with a badge on what the managed config owns.
- `/config/:section/edit`, `/config/profile/new` and
  `/config/profile/:name/edit`: forms that save a versioned edit, keep what
  the managed config owns read-only, and gate capability fields on what the
  backend declares.
- Profile delete, which first names the hot machines that will drain.
