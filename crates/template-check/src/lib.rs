//! The template and repository qualification: `ShellCheck` over every template, CI and example
//! script, Packer formatting and syntax, each template's host-independent tests, pinned workflow
//! actions, immutable release tags and the regeneration examples' marker contract. It is only
//! tests, run alone by forge-ci's `test-templates` gate.
#[cfg(test)]
mod checks;
#[cfg(test)]
mod repository;
#[cfg(test)]
mod tools;
