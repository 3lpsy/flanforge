//! The RUM contract guard: browser RUM ships off in every build input, its SDK stays pinned and
//! untracked, and the local and forge-ci bundle builds pin the same SDK bytes. It is only tests,
//! run alone by forge-ci's `test-rum-guard` gate over every exported path.
#[cfg(test)]
mod pins;
#[cfg(test)]
mod repository;
#[cfg(test)]
mod rules;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod toml_scan;
#[cfg(test)]
mod tree;
