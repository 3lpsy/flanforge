//! The template checks: `ShellCheck`, Packer and each template's host-independent tests.
use crate::tools::{bash_programs, files, run, workspace};
use std::path::{Path, PathBuf};

type Outcome = Result<(), String>;

const PACKER_TEMPLATES: [&str; 2] = [
    "templates/tart/flanforge-base.pkr.hcl",
    "templates/libvirt/flanforge-base.pkr.hcl",
];
const TEST_DIRECTORIES: [&str; 3] = [
    "templates/shared/tests",
    "templates/tart/tests",
    "templates/libvirt/tests",
];

fn packer_templates() -> Vec<PathBuf> {
    PACKER_TEMPLATES
        .iter()
        .map(|path| workspace().join(path))
        .collect()
}

fn ensure_passed(failures: &[String]) -> Outcome {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n\n"))
    }
}

#[test]
fn every_template_script_passes_shellcheck() -> Outcome {
    let mut scripts =
        files("templates", ".sh").map_err(|e| format!("cannot list the template scripts: {e}"))?;
    assert!(!scripts.is_empty(), "no template scripts found");
    // The guest programs run as root in every clone, so an empty match is a broken check.
    let programs = bash_programs("templates")
        .map_err(|e| format!("cannot list the template guest programs: {e}"))?;
    assert!(!programs.is_empty(), "no template guest programs found");
    scripts.extend(programs);
    let paths: Vec<&Path> = scripts.iter().map(PathBuf::as_path).collect();
    run("shellcheck", &paths, &["--severity=warning"])?.map_or(Ok(()), Err)
}

#[test]
fn both_packer_templates_are_formatted() -> Outcome {
    let templates = packer_templates();
    let paths: Vec<&Path> = templates.iter().map(PathBuf::as_path).collect();
    run("packer", &paths, &["fmt", "-check"])?.map_or(Ok(()), Err)
}

#[test]
fn both_packer_templates_parse() -> Outcome {
    let mut failures = Vec::new();
    for template in packer_templates() {
        failures.extend(run("packer", &[&template], &["validate", "-syntax-only"])?);
    }
    ensure_passed(&failures)
}

// Each test script runs alone with bash; they wait on fake tools' timeouts, so they run side by side.
#[test]
fn host_independent_template_tests_pass() -> Outcome {
    let mut scripts = Vec::new();
    for directory in TEST_DIRECTORIES {
        scripts.extend(files(directory, ".sh").map_err(|e| format!("{directory}: {e}"))?);
    }
    assert!(!scripts.is_empty(), "no template tests found");
    let results: Vec<_> = std::thread::scope(|scope| {
        let running: Vec<_> = scripts
            .iter()
            .map(|script| scope.spawn(move || run("bash", &[script.as_path()], &[])))
            .collect();
        running
            .into_iter()
            .map(|test| {
                test.join()
                    .unwrap_or_else(|_| Err("a template test thread panicked".into()))
            })
            .collect()
    });
    let mut failures = Vec::new();
    for result in results {
        failures.extend(result?);
    }
    ensure_passed(&failures)
}
