use std::os::unix::fs::PermissionsExt;

use super::{
    detach::detached,
    journal::{Journal, Phase, reconcile_at_start},
    selection::is_install_needed,
    target::{PREVIOUS, Target},
    trial::{MAX_STARTS, Step, Trial, next_step, roll_back},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn only_a_newer_version_or_an_asked_downgrade_installs() -> TestResult {
    assert!(!is_install_needed("0.17.3", "0.17.3", false)?);
    assert!(is_install_needed("0.17.3", "0.18.0", false)?);
    assert!(is_install_needed("0.17.3", "0.17.2", true)?);
    assert!(is_install_needed("0.17.3", "0.17.2", false).is_err());
    assert!(is_install_needed("0.17.3", "v0.18.0", false).is_err());
    assert!(is_install_needed("0.17.3", "0.18.0-rc1", false).is_err());
    Ok(())
}

fn journal(phase: Phase, version: &str) -> Journal {
    Journal {
        version: version.into(),
        phase,
        message: "m".into(),
        staged: None,
    }
}

#[test]
fn a_replaced_binary_that_runs_completes_the_install() -> TestResult {
    let state = tempfile::tempdir()?;
    journal(Phase::Replaced, "0.18.0").save(state.path())?;
    let settled = reconcile_at_start(state.path(), "0.18.0").ok_or("journal")?;
    assert_eq!(settled.phase, Phase::Complete);
    assert_eq!(Journal::read(state.path())?, Some(settled));
    Ok(())
}

#[test]
fn any_other_unfinished_install_failed() -> TestResult {
    let state = tempfile::tempdir()?;
    journal(Phase::Replaced, "0.18.0").save(state.path())?;
    assert_eq!(
        reconcile_at_start(state.path(), "0.17.3")
            .ok_or("journal")?
            .phase,
        Phase::Failed
    );
    let staged = state.path().join(".flanforged-update-abc");
    std::fs::write(&staged, b"x")?;
    Journal {
        staged: Some(staged.clone()),
        ..journal(Phase::Downloading, "0.18.0")
    }
    .save(state.path())?;
    assert_eq!(
        reconcile_at_start(state.path(), "0.17.3")
            .ok_or("journal")?
            .phase,
        Phase::Failed
    );
    assert!(!staged.exists());
    Ok(())
}

#[test]
fn a_finished_journal_is_left_alone() -> TestResult {
    let state = tempfile::tempdir()?;
    assert_eq!(reconcile_at_start(state.path(), "0.17.3"), None);
    journal(Phase::Failed, "0.18.0").save(state.path())?;
    assert_eq!(
        reconcile_at_start(state.path(), "0.18.0")
            .ok_or("journal")?
            .phase,
        Phase::Failed
    );
    Ok(())
}

#[test]
fn only_an_owned_private_executable_is_replaceable() -> TestResult {
    let directory = tempfile::tempdir()?;
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o755))?;
    let binary = directory.path().join("flanforged");
    std::fs::write(&binary, b"#!/bin/sh\n")?;
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))?;
    let target = Target::at(&binary)?;
    assert_eq!(target.mode, 0o755);
    target.ensure_current()?;
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o775))?;
    assert!(Target::at(&binary).is_err());
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o644))?;
    assert!(Target::at(&binary).is_err());
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))?;
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o777))?;
    assert!(Target::at(&binary).is_err());
    Ok(())
}

#[test]
fn a_swapped_executable_is_noticed() -> TestResult {
    let directory = tempfile::tempdir()?;
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o755))?;
    let binary = directory.path().join("flanforged");
    std::fs::write(&binary, b"old")?;
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))?;
    let target = Target::at(&binary)?;
    let previous = target.keep_previous()?;
    assert_eq!(std::fs::read(&previous)?, b"old");
    std::fs::remove_file(&binary)?;
    std::fs::write(&binary, b"new")?;
    assert!(target.ensure_current().is_err());
    Ok(())
}

#[tokio::test]
async fn a_dropped_caller_does_not_stop_detached_work() -> TestResult {
    let (started, on_start) = tokio::sync::oneshot::channel();
    let (release, on_release) = tokio::sync::oneshot::channel::<()>();
    let (finished, on_finish) = tokio::sync::oneshot::channel();
    let caller = tokio::spawn(detached(async move {
        let _ = started.send(());
        let _ = on_release.await;
        let _ = finished.send(());
        Ok(())
    }));
    on_start.await?;
    caller.abort();
    let _ = caller.await;
    let _ = release.send(());
    tokio::time::timeout(std::time::Duration::from_secs(5), on_finish).await??;
    Ok(())
}

fn trial(state_dir: &std::path::Path) -> Trial {
    Trial {
        version: "0.18.0".into(),
        state_dir: state_dir.to_path_buf(),
        arguments: vec!["daemon".into(), "run".into()],
        starts: 0,
    }
}

#[test]
fn a_release_that_never_serves_is_rolled_back_after_its_bounded_starts() -> TestResult {
    let (bin, state) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let executable = bin.path().join("flanforged");
    std::fs::write(&executable, b"new")?;
    std::fs::write(bin.path().join(PREVIOUS), b"old")?;
    journal(Phase::Replaced, "0.18.0").save(state.path())?;
    trial(state.path()).save(bin.path())?;
    let daemon = ["daemon".to_owned(), "run".to_owned()];
    assert_eq!(
        next_step(bin.path(), "0.18.0", &["update".to_owned()]),
        Step::Run
    );
    for _ in 0..MAX_STARTS {
        assert_eq!(next_step(bin.path(), "0.18.0", &daemon), Step::Run);
    }
    let Step::RollBack(failed) = next_step(bin.path(), "0.18.0", &daemon) else {
        return Err("no rollback after the bounded starts".into());
    };
    roll_back(&executable, &failed)?;
    assert_eq!(std::fs::read(&executable)?, b"old");
    assert!(!bin.path().join(PREVIOUS).exists());
    assert_eq!(next_step(bin.path(), "0.18.0", &daemon), Step::Run);
    let settled = reconcile_at_start(state.path(), "0.17.3").ok_or("journal")?;
    assert_eq!(settled.phase, Phase::Failed);
    assert!(settled.message.contains("previous binary is back"));
    Ok(())
}

#[test]
fn a_trial_for_another_version_is_stale_and_dropped() -> TestResult {
    let (bin, state) = (tempfile::tempdir()?, tempfile::tempdir()?);
    Trial {
        starts: MAX_STARTS,
        ..trial(state.path())
    }
    .save(bin.path())?;
    let daemon = ["daemon".to_owned(), "run".to_owned()];
    assert_eq!(next_step(bin.path(), "0.17.3", &daemon), Step::Run);
    assert_eq!(next_step(bin.path(), "0.18.0", &daemon), Step::Run);
    Ok(())
}
