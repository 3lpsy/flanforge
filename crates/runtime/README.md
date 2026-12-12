# flanforge-runtime

Backend-neutral guest and job execution, shared by both host adapters.

- Delivers the Forgejo Runner into a ready guest — copied from the host, or
  verified in the image — registers an ephemeral runner, waits for the one job
  handle the allocation is authorized to run, and starts it in `one-job` mode.
- Drives the guest through one control channel, so a backend can supply a
  transport of its own. This crate ships the SSH channel, opened under an
  explicit host-key trust — a key the backend generated and pinned per
  machine, or none when the operator turned verification off — with
  daemon-built options, so the operator's `ssh_config`,
  agent, and control sockets are never inherited. libvirt supplies a second
  channel over the QEMU guest agent and binds it per allocation; every step
  above the channel is written once and runs unchanged over either.
- Before it registers a runner, waits until the guest gets an HTTP answer from
  the Forgejo URL the runner will use: `/usr/bin/curl` on `api/v1/version`, no
  credential, TLS verified, one 5-second attempt every 2 seconds for up to 90
  seconds. A guest that joined its tailnet with an incomplete netmap is waited
  for; one that never reaches Forgejo, or whose image has no curl, fails while
  the allocation is still `registering`, with the last failure named.
- Supervises exactly one job against shared idle, job, and supervised-lifetime
  deadlines, and fails only a runner that exited before reaching a job. That
  error names the exit status and the end of the runner's own output, which the
  guest keeps in a private file until the daemon reads and removes it.
- Validates and shell-quotes every value interpolated into a guest command.
- Owns no host lifecycle: VM creation, storage, networking, and warm-image
  retention belong to
  [flanforge-runtime-tart](../runtime-tart/README.md) and
  [flanforge-runtime-libvirt](../runtime-libvirt/README.md).

Warm-image producers own guest hygiene. Their literal first guest step removes
an inherited completion marker, and their literal last step creates a fresh
mode-0600 regular marker. FlanForge only verifies that marker and retains the
workflow-owned state; it does not clean credentials, histories, temporary
paths, or Tailscale state.
