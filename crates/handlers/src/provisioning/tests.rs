use std::collections::BTreeMap;

use flanforge_wire::{AccountPut, ProfilePut, RegistrationTokenPut, SettingsUpdate};

use super::*;
use crate::{WebuiFault, tests_support};

fn profile_body(services: &crate::WebuiServices) -> serde_json::Value {
    let profile = services
        .config
        .current()
        .profiles
        .values()
        .next()
        .cloned()
        .unwrap_or_else(|| unreachable!("the fixture has a profile"));
    serde_json::to_value(profile).unwrap_or_else(|error| unreachable!("profile: {error}"))
}

#[tokio::test]
async fn a_profile_put_twice_reads_back_the_same_and_replaces_in_place() {
    let (services, _directory) = tests_support::services().await;
    let body = ProfilePut {
        profile: profile_body(&services),
    };
    let (first, is_new) = profile_put(&services, "declared", &body)
        .await
        .unwrap_or_else(|error| unreachable!("put: {error}"));
    assert!(is_new);
    let (second, is_new) = profile_put(&services, "declared", &body)
        .await
        .unwrap_or_else(|error| unreachable!("put again: {error}"));
    assert!(!is_new);
    assert_eq!(first, second);
    assert_eq!(
        profile_get(&services, "declared")
            .await
            .unwrap_or_else(|error| unreachable!("get: {error}")),
        first
    );

    profile_delete(&services, "declared")
        .await
        .unwrap_or_else(|error| unreachable!("delete: {error}"));
    assert_eq!(
        profile_get(&services, "declared").await,
        Err(WebuiFault::NotFound)
    );
    assert_eq!(
        profile_delete(&services, "declared").await,
        Err(WebuiFault::NotFound)
    );
}

#[tokio::test]
async fn a_profile_the_schema_refuses_writes_nothing() {
    let (services, _directory) = tests_support::services().await;
    let refused = profile_put(
        &services,
        "declared",
        &ProfilePut {
            profile: serde_json::json!({ "not_a_field": true }),
        },
    )
    .await;
    assert!(matches!(refused, Err(WebuiFault::Rejected(_))));
    assert_eq!(
        profile_get(&services, "declared").await,
        Err(WebuiFault::NotFound)
    );
}

#[tokio::test]
async fn settings_apply_without_a_version_and_refuse_host_keys() {
    let (services, _directory) = tests_support::services().await;
    let applied = settings_update(
        &services,
        &SettingsUpdate {
            changes: BTreeMap::from([("logging.level".to_owned(), serde_json::json!("debug"))]),
        },
    )
    .await;
    assert!(applied.is_ok());
    let refused = settings_update(
        &services,
        &SettingsUpdate {
            changes: BTreeMap::from([(
                "server.provisioning_token_file".to_owned(),
                serde_json::json!("/elsewhere"),
            )]),
        },
    )
    .await;
    assert!(matches!(refused, Err(WebuiFault::Rejected(_))));
}

// The provisioning API sends no version, so a write that lands between its read
// and its lock must be built on, not answered with a conflict.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_settings_patch_builds_on_a_write_that_lands_first() {
    let (services, _directory) = tests_support::services().await;
    let held = flanforge_config::EditableDocument::open(&services.config_path)
        .await
        .unwrap_or_else(|error| unreachable!("lock: {error}"));
    let version = held.version();
    let patch = {
        let services = services.clone();
        tokio::spawn(async move {
            settings_update(
                &services,
                &SettingsUpdate {
                    changes: BTreeMap::from([(
                        "logging.level".to_owned(),
                        serde_json::json!("debug"),
                    )]),
                },
            )
            .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    held.apply(
        &version,
        &BTreeMap::from([(
            "runtime.poll_seconds".to_owned(),
            flanforge_config::EditValue::Integer(7),
        )]),
        flanforge_config_model::is_ui_editable,
    )
    .await
    .unwrap_or_else(|error| unreachable!("racing write: {error}"));
    let applied = patch
        .await
        .unwrap_or_else(|error| unreachable!("join: {error}"));
    assert!(applied.is_ok(), "{applied:?}");
}

#[tokio::test]
async fn an_account_put_creates_then_replaces_the_password() {
    let (services, _directory) = tests_support::services_with(|config| {
        config.webui.authdb.enabled = true;
    })
    .await;
    let first = AccountPut {
        password: "first-password".to_owned(),
    };
    let (created, is_new) = account_put(&services, "admin", &first)
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"));
    assert!(is_new);
    let (kept, is_new) = account_put(
        &services,
        "admin",
        &AccountPut {
            password: "second-password".to_owned(),
        },
    )
    .await
    .unwrap_or_else(|error| unreachable!("replace: {error}"));
    assert!(!is_new);
    assert_eq!(kept.id, created.id);
    assert!(
        services
            .users
            .find_credentials("admin")
            .await
            .unwrap_or_else(|error| unreachable!("find: {error}"))
            .is_some()
    );

    account_delete(&services, "admin")
        .await
        .unwrap_or_else(|error| unreachable!("delete: {error}"));
    assert_eq!(
        account_delete(&services, "admin").await,
        Err(WebuiFault::NotFound)
    );
    assert_eq!(
        account_delete(&services, "../admin").await,
        Err(WebuiFault::Invalid("invalid username"))
    );
}

#[tokio::test]
async fn registration_tokens_are_stored_listed_by_name_and_forgotten() {
    let (services, directory) = tests_support::services().await;
    let token = RegistrationTokenPut {
        token: "abcdefghijklmnopqrstuvwxyz0123".to_owned(),
    };
    assert_eq!(
        registration_token_put(&services, "owner", "project", &token).await,
        Ok(true)
    );
    assert_eq!(
        registration_token_put(&services, "owner", "project", &token).await,
        Ok(false)
    );
    let listed = registration_tokens(&services)
        .await
        .unwrap_or_else(|error| unreachable!("list: {error}"));
    assert_eq!(listed.repositories, ["owner/project"]);
    let path = services.config.current().forgejo.registration_tokens_path();
    assert!(path.starts_with(directory.path()));
    let stored = std::fs::read_to_string(&path).unwrap_or_else(|error| unreachable!("{error}"));
    assert!(stored.contains("abcdefghijklmnopqrstuvwxyz0123"));

    registration_token_delete(&services, "owner", "project")
        .await
        .unwrap_or_else(|error| unreachable!("delete: {error}"));
    assert_eq!(
        registration_token_delete(&services, "owner", "project").await,
        Err(WebuiFault::NotFound)
    );
}

#[tokio::test]
async fn the_daemon_view_names_the_running_version() {
    let (services, _directory) = tests_support::services().await;
    let view = daemon(&services);
    assert_eq!(view.version, "test-version");
}
