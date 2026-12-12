//! The repository's own CI inputs: its shell scripts, the actions its workflows pull and the
//! release recipes, plus the regeneration examples' marker contract.
use crate::tools::{files, run, workspace};
use std::path::{Path, PathBuf};

type Outcome = Result<(), String>;

const ACTION_ORIGIN: &str = "https://data.forgejo.org/";

#[test]
fn every_ci_and_example_script_passes_shellcheck() -> Outcome {
    let mut scripts = Vec::new();
    for directory in ["ci", "examples"] {
        scripts.extend(files(directory, ".sh").map_err(|e| format!("{directory}: {e}"))?);
    }
    assert!(!scripts.is_empty(), "no CI or example scripts found");
    let paths: Vec<&Path> = scripts.iter().map(PathBuf::as_path).collect();
    run("shellcheck", &paths, &["--severity=warning"])?.map_or(Ok(()), Err)
}

/// An action a workflow pulls, as `owner/name@<40-hex commit>` on the Forgejo action mirror.
fn is_pinned_action(reference: &str) -> bool {
    let Some(action) = reference.strip_prefix(ACTION_ORIGIN) else {
        return false;
    };
    let Some((path, commit)) = action.split_once('@') else {
        return false;
    };
    let mut parts = path.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    matches!(owner, "actions" | "forgejo")
        && !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && commit.len() == 40
        && commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[test]
fn pinned_actions_are_told_apart() {
    let commit = "34e114876b0b11c390a56381ad16ebd13914f8d5";
    assert!(is_pinned_action(&format!(
        "{ACTION_ORIGIN}actions/checkout@{commit}"
    )));
    for unpinned in [
        format!("actions/checkout@{commit}"),
        format!("{ACTION_ORIGIN}actions/checkout@v4"),
        format!("{ACTION_ORIGIN}someone/checkout@{commit}"),
        format!("https://example.invalid/actions/checkout@{commit}"),
    ] {
        assert!(!is_pinned_action(&unpinned), "{unpinned}");
    }
}

// A floating or third-party action would run code the reviewed commit does not name.
#[test]
fn every_workflow_action_is_pinned() -> Outcome {
    let mut refused = Vec::new();
    let mut workflows = files(".github/workflows", ".yml").map_err(|e| e.to_string())?;
    if workspace()
        .join(".forgejo")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        workflows.extend(files(".forgejo/workflows", ".yml").map_err(|e| e.to_string())?);
    }
    for workflow in workflows {
        let github = workflow.starts_with(workspace().join(".github"));
        let text = std::fs::read_to_string(&workflow).map_err(|e| e.to_string())?;
        for line in text.lines() {
            let Some(reference) = line
                .trim_start()
                .trim_start_matches("- ")
                .strip_prefix("uses:")
            else {
                continue;
            };
            let reference = reference.split(" #").next().unwrap_or_default().trim();
            let pinned = if github {
                reference.starts_with("actions/")
                    && is_pinned_action(&format!("{ACTION_ORIGIN}{reference}"))
            } else {
                is_pinned_action(reference)
            };
            if !pinned {
                refused.push(format!("{}: {reference}", workflow.display()));
            }
        }
    }
    assert!(
        refused.is_empty(),
        "unpinned actions:\n{}",
        refused.join("\n")
    );
    Ok(())
}

// Published versions are immutable, so no recipe force-pushes or moves a tag.
#[test]
fn release_recipes_never_move_tags() -> Outcome {
    let justfile =
        std::fs::read_to_string(workspace().join("justfile")).map_err(|e| e.to_string())?;
    let moving: Vec<_> = justfile
        .lines()
        .filter(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            let is_git = |verb: &str| words.windows(2).any(|w| w[0] == "git" && w[1] == verb);
            (is_git("push") || is_git("tag"))
                && words
                    .iter()
                    .any(|w| *w == "--force" || *w == "-f" || (w.starts_with("--force-")))
        })
        .collect();
    assert!(moving.is_empty(), "{moving:?}");
    Ok(())
}

// The public regeneration examples hand the retention marker to the daemon; their contract script
// extracts and runs each step, so it runs whole.
#[test]
fn regeneration_examples_keep_the_marker_contract() -> Outcome {
    let script = workspace().join("examples/tests/regeneration-workflows.sh");
    run("bash", &[script.as_path()], &[])?.map_or(Ok(()), Err)
}
