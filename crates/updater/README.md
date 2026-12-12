# flanforge-updater

The daemon's self-update to one exact signed release. `UpdateController` serves the update API's
status, check and install, and `PendingInstall` is what the daemon hands back to `main` once it
has drained.

- Check: fetch `<asset>.sha256` and `<asset>.sig` from `updater.release_url_template`, verify the
  signature with `flanforge-update` and remember the signed digest for ten minutes as the
  `release_id`.
- Install: re-verify, stream the asset into a `.flanforged-update-*` file beside the executable,
  and require the signed digest and `--version`. On macOS it must also meet the running binary's
  designated code requirement. Admission closes only when no allocation is in flight, then the
  daemon drains.
- Restart: rename the staged file over the executable, keep `.flanforged-previous`, and exec it
  with the same arguments. A failed exec puts the previous binary back.
- Trial: `.flanforged-trial` beside the executable counts the new release's starts until it
  listens. After three starts that never listened, the next one puts `.flanforged-previous` back,
  journals the install failed and execs it.
- `server-update.json` in the state directory journals each step. `reconcile_at_start` settles it
  once the daemon listens.

The target must be a regular executable this process owns, in a directory only its owner (or
root) can write. A container image or a root-owned package install reports itself blocked.
