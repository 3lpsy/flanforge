# flanforge-forgejo

Narrow Forgejo client for ephemeral runners and the jobs they are bound to.

- Registers one ephemeral runner per allocation through the runner protocol's
  `Register` call, with the repository's registration token. Only the returned
  runner uuid and token leave the client; the registration token never does.
- Reads registration tokens from the private JSON file
  `forgejo.registration_tokens_file`, afresh on every registration, so a
  rotated token needs no restart.
- Detects the job routes from the server version, cached for ten minutes:
  Forgejo 16 and newer list a run's jobs to readers, Forgejo 15 searches jobs
  for repository owners only, and anything older is refused. No caller
  branches on the version.
- Binds at most one listed job to the signed `run_id` and configured job name,
  explains an empty wait, and reports the bound job's state for supervision.
- Reads whether a branch is protected from the branch API, because Forgejo
  signs the `ref_protected` claim false for every run. A tag or pull request
  ref is never looked up and reads unprotected.
- Never deletes a runner. Forgejo removes an ephemeral runner after its job,
  and its offline-runner cleanup removes one that never got a job.
- Bounds and validates every remote response before returning a typed model,
  holds the read-only API token in a wrapper that cannot be printed, and
  redacts tokens and job handles in `Debug`; no error variant carries a secret.
- Classifies a failure as retryable, absent, or a rejection that names its
  fix, but neither retries nor schedules: polling belongs to the caller.
