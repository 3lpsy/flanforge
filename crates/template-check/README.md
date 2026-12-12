# flanforge-template-check

The template and repository qualification. The crate is only tests; forge-ci's
`test-templates` gate runs it alone.

- ShellCheck over every template, CI and example script, the extensionless guest programs included.
- Packer formatting and syntax for both templates.
- Each template's host-independent tests: every `.sh` under
  `templates/{shared,tart,libvirt}/tests`, run with bash against fake tools, side by side.
- Workflow actions are pinned mirror commits, release recipes never move a
  tag, and the regeneration examples keep their marker contract.
- Needs `shellcheck`, `packer` and `bash` on `PATH`.
