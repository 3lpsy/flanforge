use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, Uri, header::AUTHORIZATION},
    response::{IntoResponse, Response},
    routing::get,
};
use flanforge_identifiers::RepositoryName;
use serde_json::{Value, json};
use validator::Validate;

use super::{
    BoundJob, JobApi, JobBinding, JobDiagnosis, JobPoll, JobState,
    detect::job_api_for,
    diagnosis::{diagnose_jobs, is_dependent_job_finished},
    select::{self, JobReject, job_reject},
    state,
};
use crate::{
    ForgejoClient, ForgejoError,
    models::ActionRunJob,
    test_support::{
        API_TOKEN, FORGEJO_15, FORGEJO_16, binding, repository, serve, serve_with_tokens,
        with_version, write_file,
    },
};

/// Selection's bound handle, which the selection tests compare.
fn select_job_handle(
    jobs: Vec<ActionRunJob>,
    binding: &JobBinding<'_>,
) -> Result<Option<String>, ForgejoError> {
    select::select_job_handle(jobs, binding).map(|bound| bound.map(|bound| bound.handle))
}

#[test]
fn job_handle_selection_fails_closed_on_ambiguity_or_mismatch() {
    assert_eq!(select_job_handle(Vec::new(), &binding()), Ok(None));
    assert_eq!(
        select_job_handle(vec![job(), job()], &binding()),
        Err(ForgejoError::Api)
    );

    // Every structural and policy failure inside the authorized run stays
    // fatal, and each names its own condition rather than sharing one message.
    for (mutate, reject) in [
        (
            (|job: &mut ActionRunJob| job.name = "untrusted-build".into()) as fn(&mut ActionRunJob),
            JobReject::Name,
        ),
        (|job| job.status = "running".into(), JobReject::Status),
        (
            |job| job.runs_on = vec!["macos-other".into()],
            JobReject::Label,
        ),
        (
            |job| job.handle = "$(touch /tmp/host)".into(),
            JobReject::Structure {
                field: "handle",
                code: "handle",
            },
        ),
        (
            |job| job.runs_on = vec!["macos-allocation;touch".into()],
            JobReject::Structure {
                field: "runs_on",
                code: "runner_labels",
            },
        ),
    ] {
        let mut hostile = job();
        mutate(&mut hostile);
        assert_eq!(job_reject(&hostile, &binding()), Some(reject));
        assert_eq!(
            select_job_handle(vec![hostile], &binding()),
            Err(ForgejoError::Api)
        );
    }
}

/// CORE-321: Forgejo publishes the handle as an opaque run-attempt identifier
/// and reserves the right to stop minting UUIDs, so any bounded shell-safe
/// token must bind while an unbounded or hostile one must not.
#[test]
fn an_opaque_job_handle_binds_but_an_unbounded_or_hostile_one_does_not() {
    let with_handle = |handle: &str| {
        let mut job = job();
        job.handle = handle.into();
        job
    };
    let longest = "a".repeat(128);
    for handle in [
        "job_01HZX3QK",
        "33ba7d51-59c6-44f8-9d2b-1b94f4033973",
        "forgejo:run.42-1",
        longest.as_str(),
    ] {
        assert!(with_handle(handle).validate().is_ok(), "{handle}");
        assert_eq!(
            job_reject(&with_handle(handle), &binding()),
            None,
            "{handle}"
        );
        assert_eq!(
            select_job_handle(vec![with_handle(handle)], &binding()),
            Ok(Some(handle.to_owned())),
            "{handle}"
        );
    }

    let too_long = "a".repeat(129);
    for handle in [
        "",
        too_long.as_str(),
        "$(touch /tmp/host)",
        "job'01HZX3QK",
        "job 01HZX3QK",
        "job;touch",
        "job\n01HZX3QK",
    ] {
        assert!(with_handle(handle).validate().is_err(), "{handle:?}");
        assert_eq!(
            job_reject(&with_handle(handle), &binding()),
            Some(JobReject::Structure {
                field: "handle",
                code: "handle",
            }),
            "{handle:?}"
        );
        assert_eq!(
            select_job_handle(vec![with_handle(handle)], &binding()),
            Err(ForgejoError::Api),
            "{handle:?}"
        );
    }
}

/// ARCH-323: Forgejo keeps a job only when its whole `runs_on` is covered by
/// the query labels, so a one-label search never returns a job carrying an
/// extra entry. The daemon's own check must be that same equality.
#[test]
fn an_extra_runs_on_entry_is_rejected_because_the_search_can_never_return_it() {
    for extra in [
        vec!["macos-allocation".into(), "macos".into()],
        vec!["macos".into(), "macos-allocation".into()],
    ] {
        let mut wider = job();
        wider.runs_on = extra.clone();
        assert_eq!(job_reject(&wider, &binding()), Some(JobReject::Label));
        assert_eq!(
            select_job_handle(vec![wider], &binding()),
            Err(ForgejoError::Api),
            "{extra:?}"
        );
    }

    // The exact single label still binds.
    assert_eq!(
        select_job_handle(vec![job()], &binding()),
        Ok(Some(job().handle))
    );
}

/// ARCH-323: the unlabelled re-read must blame the dependent job only on a
/// signal further polling cannot change, so a slow queue keeps its wait.
#[test]
fn only_a_settled_same_run_job_with_an_unmatchable_runs_on_is_blamed() {
    let mismatched = || {
        let mut job = job();
        job.runs_on = vec!["macos-allocation".into(), "macos".into()];
        job
    };
    assert_eq!(
        diagnose_jobs(vec![mismatched()], &binding()),
        JobDiagnosis::RunsOnMismatch(vec!["macos-allocation".into(), "macos".into()])
    );
    // A job that never carried the label at all is the same misconfiguration.
    let mut foreign_label = job();
    foreign_label.runs_on = vec!["macos-13".into()];
    assert_eq!(
        diagnose_jobs(vec![foreign_label], &binding()),
        JobDiagnosis::RunsOnMismatch(vec!["macos-13".into()])
    );

    // Everything that is merely "not queued yet" keeps waiting.
    let blocked = |mutate: fn(&mut ActionRunJob)| {
        let mut job = mismatched();
        mutate(&mut job);
        diagnose_jobs(vec![job], &binding())
    };
    assert_eq!(diagnose_jobs(Vec::new(), &binding()), JobDiagnosis::Pending);
    assert_eq!(
        diagnose_jobs(vec![job()], &binding()),
        JobDiagnosis::Pending,
        "a correctly queued job is not a fault"
    );
    assert_eq!(
        blocked(|job| job.status = "running".into()),
        JobDiagnosis::Pending
    );
    assert_eq!(
        blocked(|job| job.name = "another-build".into()),
        JobDiagnosis::Pending
    );
    assert_eq!(
        blocked(|job| job.runs_on = vec!["macos-allocation;touch".into()]),
        JobDiagnosis::Pending,
        "an unreadable record decides nothing"
    );

    // A run this allocation did not sign, or a Forgejo that publishes no run,
    // cannot be attributed — and two candidates blame neither.
    assert_eq!(
        blocked(|job| job.run_id = Some(43)),
        JobDiagnosis::Unattributed
    );
    assert_eq!(blocked(|job| job.run_id = None), JobDiagnosis::Unattributed);
    let mut sibling = mismatched();
    sibling.handle = "2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0d1".into();
    assert_eq!(
        diagnose_jobs(vec![mismatched(), sibling], &binding()),
        JobDiagnosis::Ambiguous
    );

    // Each answer names itself, so a phase timeout says which one it carried.
    let reasons = [
        JobDiagnosis::Pending,
        JobDiagnosis::Unattributed,
        JobDiagnosis::Ambiguous,
        JobDiagnosis::RunsOnMismatch(Vec::new()),
        JobDiagnosis::Finished,
    ]
    .map(|diagnosis| diagnosis.reason());
    assert_eq!(
        reasons
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        reasons.len()
    );
    assert!(reasons.iter().all(|reason| !reason.is_empty()));
}

/// ARCH-323: the diagnosis must drop the `labels` filter, or Forgejo answers
/// with the same empty list that caused the wait.
#[tokio::test]
async fn the_wait_diagnosis_queries_the_same_endpoint_without_the_label_filter() {
    let application = Router::new().route(
        "/api/v1/repos/owner/project/actions/runners/jobs",
        get(|Query(query): Query<HashMap<String, String>>| async move {
            if query.contains_key("labels") {
                // The server's own filter drops a job carrying an extra label.
                return Json(json!(null));
            }
            Json(json!([{
                "id": 7,
                "attempt": 1,
                "run_id": 42,
                "handle": "33ba7d51-59c6-44f8-9d2b-1b94f4033973",
                "name": "apple-build",
                "runs_on": ["macos-allocation", "macos"],
                "status": "waiting"
            }]))
        }),
    );
    let client = serve(with_version(application, FORGEJO_15)).await;

    assert_eq!(
        client.poll_job(&repository(), &binding()).await,
        Ok(JobPoll::Waiting(JobDiagnosis::RunsOnMismatch(vec![
            "macos-allocation".into(),
            "macos".into()
        ])))
    );
}

/// CORE-322: `attempt` is a per-job counter on a different row from the signed
/// one, so a re-run of either job must not stop the allocation binding.
#[test]
fn a_diverged_attempt_counter_does_not_block_the_authorized_run() {
    let mut reran = job();
    reran.attempt = 7;
    assert_eq!(
        select_job_handle(vec![reran], &binding()),
        Ok(Some("33ba7d51-59c6-44f8-9d2b-1b94f4033973".into()))
    );
}

/// SEC-009: the label is published to the workflow by design, so only the
/// signed run ID decides which listed job may be bound.
#[test]
fn only_the_signed_run_can_bind_and_a_foreign_run_is_not_an_error() {
    let mut foreign = job();
    foreign.run_id = Some(43);
    // Alone, a decoy is simply not our job: keep polling rather than fail the
    // allocation, which repository code could otherwise trigger at will.
    assert_eq!(select_job_handle(vec![foreign], &binding()), Ok(None));

    for order in [false, true] {
        let mut foreign = job();
        foreign.run_id = Some(43);
        foreign.handle = "2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0d1".into();
        let mut jobs = vec![foreign, job()];
        if order {
            jobs.reverse();
        }
        assert_eq!(
            select_job_handle(jobs, &binding()),
            Ok(Some("33ba7d51-59c6-44f8-9d2b-1b94f4033973".into())),
            "reversed: {order}"
        );
    }

    // Cardinality applies to the run-matched subset, not the raw listing.
    let mut jobs: Vec<ActionRunJob> = (0..64)
        .map(|_| {
            let mut foreign = job();
            foreign.run_id = Some(43);
            foreign
        })
        .collect();
    jobs.push(job());
    assert_eq!(
        select_job_handle(jobs, &binding()),
        Ok(Some("33ba7d51-59c6-44f8-9d2b-1b94f4033973".into()))
    );

    // Two jobs inside the signed run are genuinely undecidable.
    let mut sibling = job();
    sibling.handle = "2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0d1".into();
    assert_eq!(
        select_job_handle(vec![job(), sibling], &binding()),
        Err(ForgejoError::Api)
    );
}

/// Forgejo publishes a job's run only from v16. An absent field is that older
/// shape and must still bind on the label, or every allocation fails; a field
/// that is present but unusable is an anomaly and must not bind at all.
#[test]
fn an_absent_run_id_falls_back_while_an_unusable_one_does_not_bind() {
    let mut older_forge = job();
    older_forge.run_id = None;
    assert_eq!(
        select_job_handle(vec![older_forge], &binding()),
        Ok(Some(job().handle))
    );

    for value in [Some(0), Some(-1)] {
        let mut unusable = job();
        unusable.run_id = value;
        assert_eq!(
            select_job_handle(vec![unusable], &binding()),
            Ok(None),
            "{value:?}"
        );
    }
}

/// A present run id must keep binding even when another listed job lacks one,
/// so one unclassifiable entry cannot downgrade the filter for the rest.
#[test]
fn one_job_without_a_run_id_does_not_drop_the_filter_for_the_others() {
    let mut absent = job();
    absent.run_id = None;
    absent.handle = "2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0d1".into();
    let mut foreign = job();
    foreign.run_id = Some(43);
    foreign.handle = "3c2e4a7d-4b35-4a6a-8b1c-9b63b2c7a1e2".into();

    // The genuine job is the only one from the signed run, so it still binds.
    assert_eq!(
        select_job_handle(vec![absent, foreign, job()], &binding()),
        Ok(Some(job().handle))
    );
}

/// ARCH-613: the reject conditions used to share one message carrying only the
/// signed attempt. Each must now name itself, and none may print the
/// per-allocation label or the opaque handle.
#[test]
fn each_reject_condition_names_itself_without_logging_the_label_or_handle() {
    type RejectCase = (fn(&mut ActionRunJob), &'static str);
    let cases: [RejectCase; 6] = [
        (|job| job.run_id = Some(43), "reason=\"foreign_run\""),
        (|job| job.name = "untrusted-build".into(), "reason=\"name\""),
        (|job| job.status = "running".into(), "reason=\"status\""),
        (
            |job| job.runs_on = vec!["macos-other".into()],
            "reason=\"label\"",
        ),
        (
            |job| job.handle = "$(touch /tmp/host)".into(),
            "reason=\"structure\"",
        ),
        (|_| (), "reason=\"ambiguous\""),
    ];
    for (mutate, expected) in cases {
        let mut rejected = job();
        mutate(&mut rejected);
        let jobs = if expected.contains("ambiguous") {
            let mut sibling = job();
            sibling.handle = "2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0d1".into();
            vec![rejected, sibling]
        } else {
            vec![rejected]
        };
        let (_, logged) =
            flanforge_test_support::capture_logs(|| select_job_handle(jobs, &binding()));
        assert!(logged.contains(expected), "{expected}: {logged}");
        assert!(
            !logged.contains("macos-allocation"),
            "label logged: {logged}"
        );
        assert!(
            !logged.contains("33ba7d51-59c6-44f8-9d2b-1b94f4033973"),
            "handle logged: {logged}"
        );
    }

    // The success line is the same rule: run and attempt, never the handle.
    let (selected, logged) =
        flanforge_test_support::capture_logs(|| select_job_handle(vec![job()], &binding()));
    assert!(selected.is_ok());
    assert!(
        logged.contains("run_id=42") && logged.contains("attempt=1"),
        "{logged}"
    );
    assert!(
        !logged.contains("33ba7d51-59c6-44f8-9d2b-1b94f4033973"),
        "{logged}"
    );
    assert!(!logged.contains("macos-allocation"), "{logged}");
}

fn job() -> ActionRunJob {
    ActionRunJob {
        id: 7,
        attempt: 1,
        run_id: Some(42),
        handle: "33ba7d51-59c6-44f8-9d2b-1b94f4033973".into(),
        name: "apple-build".into(),
        runs_on: vec!["macos-allocation".into()],
        status: "waiting".into(),
        task_id: 0,
    }
}

#[test]
fn the_version_selects_the_job_routes() {
    for (version, expected) in [
        ("15.0.6+gitea-1.22.0", Some(JobApi::OwnerSearch)),
        ("16.0.6+gitea-1.22.0", Some(JobApi::RunJobs)),
        ("17.0.0+gitea-1.22.0", Some(JobApi::RunJobs)),
        ("16.0.0-dev-12-abcdef+gitea-1.22.0", Some(JobApi::RunJobs)),
        ("1.22.3", None),
        // A custom build is likelier to be new than old.
        ("garbage", Some(JobApi::RunJobs)),
    ] {
        assert_eq!(job_api_for(version), expected, "{version}");
    }
}

#[tokio::test]
async fn one_version_read_serves_every_lookup_until_it_expires() {
    let fake = Fake::new(Ok(FORGEJO_15), StatusCode::OK, json!(null));
    let client = fake.serve(None).await;
    for _ in 0..3 {
        assert!(client.poll_job(&repository(), &binding()).await.is_ok());
    }
    assert_eq!(fake.count("/api/v1/version"), 1);
    assert_eq!(
        fake.count("/api/v1/repos/owner/project/actions/runners/jobs?labels=macos-allocation"),
        3
    );

    // An in-place upgrade switches routes once the answer expires.
    fake.set_version(Ok(FORGEJO_16));
    assert!(client.poll_job(&repository(), &binding()).await.is_ok());
    assert_eq!(fake.count("/api/v1/version"), 1);
    expire_detection().await;
    assert!(client.poll_job(&repository(), &binding()).await.is_ok());
    assert_eq!(fake.count("/api/v1/version"), 2);
    assert_eq!(
        fake.count("/api/v1/repos/owner/project/actions/runs/42/jobs"),
        1
    );
}

#[tokio::test]
async fn a_failed_first_read_is_not_cached_and_a_failed_refresh_keeps_the_answer() {
    let fake = Fake::new(
        Err(StatusCode::SERVICE_UNAVAILABLE),
        StatusCode::OK,
        json!(null),
    );
    let client = fake.serve(None).await;
    assert_eq!(
        client.poll_job(&repository(), &binding()).await,
        Err(ForgejoError::Transient(StatusCode::SERVICE_UNAVAILABLE))
    );
    // A refused token is a credential error, never an unparseable version.
    fake.set_version(Err(StatusCode::UNAUTHORIZED));
    assert_eq!(
        client.poll_job(&repository(), &binding()).await,
        Err(ForgejoError::Credential)
    );
    fake.set_version(Ok(FORGEJO_15));
    assert!(client.poll_job(&repository(), &binding()).await.is_ok());
    assert_eq!(fake.count("/api/v1/version"), 3);

    fake.set_version(Err(StatusCode::SERVICE_UNAVAILABLE));
    expire_detection().await;
    for _ in 0..2 {
        assert!(client.poll_job(&repository(), &binding()).await.is_ok());
    }
    assert_eq!(
        fake.count("/api/v1/version"),
        5,
        "each call retries the refresh"
    );
    assert_eq!(
        fake.count("/api/v1/repos/owner/project/actions/runners/jobs"),
        3
    );
}

#[tokio::test]
async fn an_unsupported_server_blocks_registration_and_lookup_alike() {
    let fake = Fake::new(Ok("1.22.3"), StatusCode::OK, json!([run_job()]));
    let client = fake.serve(None).await;
    let bound = BoundJob {
        id: 7,
        handle: job().handle,
    };
    assert_eq!(
        client
            .register_ephemeral_runner(&repository(), "flanforged-test", "macos-allocation")
            .await
            .map(|runner| runner.id),
        Err(ForgejoError::Unsupported)
    );
    assert_eq!(
        client.poll_job(&repository(), &binding()).await,
        Err(ForgejoError::Unsupported)
    );
    assert_eq!(
        client.job_state(&repository(), &binding(), &bound).await,
        Err(ForgejoError::Unsupported)
    );
    assert_eq!(fake.requests(), ["/api/v1/version"]);
}

#[tokio::test]
async fn each_job_route_names_the_fix_for_a_refusal() {
    let owner = Fake::new(Ok(FORGEJO_15), StatusCode::FORBIDDEN, json!(null));
    assert_eq!(
        owner
            .serve(None)
            .await
            .poll_job(&repository(), &binding())
            .await,
        Err(ForgejoError::OwnerRequired)
    );

    let bound = BoundJob {
        id: 7,
        handle: job().handle,
    };
    for (listing, repository_read, expected) in [
        (
            StatusCode::FORBIDDEN,
            StatusCode::OK,
            ForgejoError::ReadDenied,
        ),
        (
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND,
            ForgejoError::ReadDenied,
        ),
        (StatusCode::NOT_FOUND, StatusCode::OK, ForgejoError::Absent),
    ] {
        let mut reader = Fake::new(Ok(FORGEJO_16), listing, json!(null));
        reader.repository = repository_read;
        let client = reader.serve(None).await;
        assert_eq!(
            client.poll_job(&repository(), &binding()).await,
            Err(expected),
            "{listing} {repository_read}"
        );
        // Neither 404 outcome is a job state, so supervision never reads one as completion.
        assert_eq!(
            client.job_state(&repository(), &binding(), &bound).await,
            Err(expected)
        );
    }
}

#[tokio::test]
async fn a_run_listing_binds_only_the_allocation_job_with_one_request() {
    let job_named = |id: i64, name: &str, runs_on: &str, status: &str| {
        let mut job = run_job();
        job["id"] = json!(id);
        job["name"] = json!(name);
        job["runs_on"] = json!([runs_on]);
        job["status"] = json!(status);
        job["handle"] = json!(format!("2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0{id:02}"));
        job
    };
    let listing = json!([
        job_named(1, "allocate", "docker", "running"),
        job_named(2, "lint", "ubuntu", "waiting"),
        // Forgejo 15's search never lists a blocked job, so neither may this.
        job_named(3, "notarize", "macos-allocation", "blocked"),
        run_job(),
    ]);
    let fake = Fake::new(Ok(FORGEJO_16), StatusCode::OK, listing);
    let client = fake.serve(None).await;

    assert_eq!(
        client.poll_job(&repository(), &binding()).await,
        Ok(JobPoll::Bound(BoundJob {
            id: 7,
            handle: job().handle
        }))
    );
    assert_eq!(
        fake.requests(),
        [
            "/api/v1/version",
            "/api/v1/repos/owner/project/actions/runs/42/jobs"
        ]
    );
}

/// A cancelled or skipped run never dispatches the dependent job, so the wait
/// ends at once instead of holding the guest until the idle timeout.
#[test]
fn only_a_signed_run_whose_named_jobs_all_ended_is_finished() {
    let with = |status: &str| {
        let mut job = job();
        job.status = status.into();
        job
    };
    for status in ["cancelled", "skipped", "success", "failure"] {
        assert!(
            is_dependent_job_finished(&[with(status)], &binding()),
            "a {status} dependent job kept the wait"
        );
    }
    for status in ["waiting", "blocked", "running"] {
        assert!(!is_dependent_job_finished(&[with(status)], &binding()));
    }
    assert!(!is_dependent_job_finished(&[], &binding()));
    // A matrix copy still queued can still be dispatched.
    assert!(!is_dependent_job_finished(
        &[with("cancelled"), with("waiting")],
        &binding()
    ));
    let mut foreign = with("cancelled");
    foreign.run_id = Some(43);
    assert!(!is_dependent_job_finished(&[foreign], &binding()));
    let mut other = with("cancelled");
    other.name = "another-build".into();
    assert!(!is_dependent_job_finished(&[other], &binding()));
    // A run cancelled before the job's `needs` resolved lists its runs-on template.
    let template = |status: &str| {
        let mut job = with(status);
        job.runs_on = vec!["${{ needs.allocate.outputs.runner_label }}".into()];
        job
    };
    assert!(is_dependent_job_finished(
        &[template("cancelled")],
        &binding()
    ));
    assert!(!is_dependent_job_finished(
        &[template("blocked")],
        &binding()
    ));
}

#[tokio::test]
async fn a_run_listing_reports_a_dependent_job_that_ended_unbound() {
    let mut cancelled = run_job();
    cancelled["status"] = json!("cancelled");
    let fake = Fake::new(Ok(FORGEJO_16), StatusCode::OK, json!([cancelled]));
    assert_eq!(
        fake.serve(None)
            .await
            .poll_job(&repository(), &binding())
            .await,
        Ok(JobPoll::Waiting(JobDiagnosis::Finished))
    );
}

#[tokio::test]
async fn a_run_listing_job_from_another_run_does_not_bind() {
    let mut foreign = run_job();
    foreign["run_id"] = json!(43);
    let fake = Fake::new(Ok(FORGEJO_16), StatusCode::OK, json!([foreign]));
    assert!(matches!(
        fake.serve(None)
            .await
            .poll_job(&repository(), &binding())
            .await,
        Ok(JobPoll::Waiting(_))
    ));
}

#[tokio::test]
async fn a_sibling_job_without_runs_on_does_not_break_the_run_listing() {
    // Forgejo lists a job with no `runs-on`, such as a reusable-workflow caller, as `null`.
    let mut caller = run_job();
    caller["id"] = json!(6);
    caller["name"] = json!("call-lint");
    caller["handle"] = json!("2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f006");
    caller["runs_on"] = Value::Null;
    let fake = Fake::new(Ok(FORGEJO_16), StatusCode::OK, json!([caller, run_job()]));
    let client = fake.serve(None).await;
    let bound = BoundJob {
        id: 7,
        handle: job().handle,
    };

    assert_eq!(
        client.poll_job(&repository(), &binding()).await,
        Ok(JobPoll::Bound(bound.clone()))
    );
    assert_eq!(
        client.job_state(&repository(), &binding(), &bound).await,
        Ok(JobState::Waiting)
    );
}

#[test]
fn the_bound_job_state_follows_the_observation_table() {
    let bound = BoundJob {
        id: 7,
        handle: job().handle,
    };
    let listed = |status: &str, task_id: i64| {
        let mut job = job();
        job.status = status.into();
        job.task_id = task_id;
        vec![job]
    };
    let mut rerun = job();
    rerun.handle = "2f1d3f6c-3a24-4f5f-9a0b-8a52a1b6f0d1".into();
    let mut other = job();
    other.id = 8;
    let finished = |picked| Ok(JobState::Finished { picked });
    for (jobs, expected) in [
        (listed("waiting", 0), Ok(JobState::Waiting)),
        (listed("blocked", 0), Ok(JobState::Waiting)),
        (listed("running", 3), Ok(JobState::Running)),
        (listed("success", 3), finished(true)),
        (listed("failure", 3), finished(true)),
        (listed("cancelled", 0), finished(false)),
        (listed("skipped", 0), finished(false)),
        (vec![rerun], finished(false)),
        (vec![other], finished(false)),
        (Vec::new(), finished(false)),
        (listed("unknown", 0), Err(ForgejoError::Malformed)),
    ] {
        assert_eq!(state::job_state(&jobs, &bound), expected, "{jobs:?}");
    }
}

#[tokio::test]
async fn readiness_reports_the_server_tokens_and_each_repository() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let tokens = directory.path().join("registration-tokens.json");
    write_file(
        &tokens,
        &json!({"owner/project": "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789"}).to_string(),
        0o600,
    );
    let hidden =
        RepositoryName::new("owner/hidden").unwrap_or_else(|error| unreachable!("{error}"));
    let fake = Fake::new(Ok(FORGEJO_15), StatusCode::FORBIDDEN, json!(null));
    let readiness = fake
        .serve(Some(&tokens))
        .await
        .readiness(&[repository(), hidden])
        .await;

    assert_eq!(
        readiness
            .server
            .as_ref()
            .map(|server| server.version.as_str()),
        Ok(FORGEJO_15)
    );
    assert_eq!(readiness.registration_tokens, Ok(1));
    let findings: Vec<_> = readiness
        .repositories
        .iter()
        .map(|finding| (finding.readable, finding.owner_search))
        .collect();
    assert_eq!(
        findings,
        [
            (Ok(()), Some(Err(ForgejoError::OwnerRequired))),
            (
                Err(ForgejoError::ReadDenied),
                Some(Err(ForgejoError::OwnerRequired))
            ),
        ]
    );

    // Forgejo 16 needs no owner search, so readiness does not probe it.
    let reader = Fake::new(Ok(FORGEJO_16), StatusCode::OK, json!(null));
    let readiness = reader.serve(None).await.readiness(&[repository()]).await;
    assert_eq!(readiness.repositories[0].owner_search, None);
    assert!(readiness.registration_tokens.is_err());
}

/// A fake Forgejo that records every request path and refuses any request
/// without the API token, the version read included.
#[derive(Clone)]
struct Fake {
    version: Arc<Mutex<Result<&'static str, StatusCode>>>,
    listing: StatusCode,
    repository: StatusCode,
    jobs: Value,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn new(version: Result<&'static str, StatusCode>, listing: StatusCode, jobs: Value) -> Self {
        Self {
            version: Arc::new(Mutex::new(version)),
            listing,
            repository: StatusCode::OK,
            jobs,
            requests: Arc::default(),
        }
    }

    async fn serve(&self, tokens: Option<&std::path::Path>) -> ForgejoClient {
        let application = Router::new().fallback(answer).with_state(self.clone());
        serve_with_tokens(application, tokens).await
    }

    fn set_version(&self, version: Result<&'static str, StatusCode>) {
        if let Ok(mut current) = self.version.lock() {
            *current = version;
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .map(|requests| requests.clone())
            .unwrap_or_default()
    }

    fn count(&self, path: &str) -> usize {
        self.requests()
            .iter()
            .filter(|request| request.as_str() == path)
            .count()
    }
}

async fn answer(State(fake): State<Fake>, uri: Uri, headers: HeaderMap) -> Response {
    let request = uri.path_and_query().map_or("", |path| path.as_str());
    if let Ok(mut requests) = fake.requests.lock() {
        requests.push(request.to_owned());
    }
    let bearer = format!("Bearer {API_TOKEN}");
    if headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        != Some(&bearer)
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let path = uri.path();
    if path == "/api/v1/version" {
        let version = fake
            .version
            .lock()
            .map_or(Err(StatusCode::IM_A_TEAPOT), |version| *version);
        return match version {
            Ok(version) => Json(json!({ "version": version })).into_response(),
            Err(status) => status.into_response(),
        };
    }
    if path == "/api/v1/repos/owner/project" {
        return (fake.repository, Json(json!({}))).into_response();
    }
    if path.ends_with("/actions/runners/jobs") || path.contains("/actions/runs/") {
        return (fake.listing, Json(fake.jobs)).into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

/// Moves the clock past the detection window.
async fn expire_detection() {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(601)).await;
    tokio::time::resume();
}

/// The allocation's job as the Forgejo 16 run listing shows it.
fn run_job() -> Value {
    json!({
        "id": 7,
        "attempt": 1,
        "run_id": 42,
        "handle": "33ba7d51-59c6-44f8-9d2b-1b94f4033973",
        "name": "apple-build",
        "runs_on": ["macos-allocation"],
        "status": "waiting",
        "task_id": 0
    })
}
