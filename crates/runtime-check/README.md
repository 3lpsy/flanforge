# flanforge-runtime-check

The forge-ci bundle and image harness for an exact `flanforged` executable.
It never builds the daemon: it starts the candidate against libvirt's
in-process mock driver and reports each case.

- Invoked as `flanforge-runtime-check --request PATH`. The request is a
  bounded JSON document opened without following symlinks, with
  `deny_unknown_fields`, naming a non-empty subset of the cases once each.
- Cases: `health` (`/healthz`), `ui` (the embedded UI, its policy and the
  pinned SDK), `rum-off` (RUM stays off for a signed-in caller, using an
  account the candidate's own CLI created) and `layout` (the image's account,
  home, SSH directory, state default and the tools the defaults name).
- The daemon runs from the libvirt starter config pointed at loopback, a
  private state directory and `test:///default`, with a cleared environment
  in its own process group, so a stop also reaps the helpers it ran.
- forge-ci's `test-runtime` and `test-runtime-image` gates run it.
