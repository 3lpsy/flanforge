use super::*;
use crate::tests_support;

#[tokio::test]
async fn meta_blanks_identity_for_anonymous_private_callers() {
    let (services, _directory) = tests_support::services().await;

    // Fresh install: authdb on, no users — the bootstrap hint shows.
    let anonymous = handle(&services, None).await;
    assert!(
        anonymous.version.is_empty(),
        "not empty: {:?}",
        anonymous.version
    );
    assert!(
        anonymous.backend.is_empty(),
        "not empty: {:?}",
        anonymous.backend
    );
    assert!(anonymous.authdb_enabled);
    assert!(!anonymous.oidc_enabled);
    assert!(anonymous.needs_bootstrap);
    assert!(anonymous.user.is_none());

    tests_support::seed_user(&services, "dev", "a-long-password").await;
    let session = tests_support::signed_in(&services, "dev", "a-long-password").await;
    let signed_in = handle(&services, Some(&session)).await;
    assert_eq!(signed_in.version, services.version);
    assert!(
        !signed_in.backend.is_empty(),
        "empty: {:?}",
        signed_in.backend
    );
    assert!(!signed_in.needs_bootstrap);
    assert_eq!(
        signed_in.user.map(|user| user.username),
        Some("dev".to_owned())
    );
}

#[tokio::test]
async fn rum_reaches_signed_in_callers_only_even_on_a_public_deployment() {
    let (services, _directory) = tests_support::services_with(|config| {
        config.webui.public_read_only = true;
        config.webui.rum = flanforge_config_model::WebuiRumConfig {
            enabled: true,
            organization: "example-org".to_owned(),
            client_token: "example-token".to_owned(),
            ..flanforge_config_model::WebuiRumConfig::default()
        };
    })
    .await;
    assert_eq!(handle(&services, None).await.rum, None);
    tests_support::seed_user(&services, "operator", "a-long-password").await;
    let session = tests_support::signed_in(&services, "operator", "a-long-password").await;
    let rum = handle(&services, Some(&session))
        .await
        .rum
        .unwrap_or_else(|| unreachable!("signed in"));
    assert_eq!(
        (
            rum.organization.as_str(),
            rum.client_token.as_str(),
            rum.site.as_str()
        ),
        ("example-org", "example-token", "")
    );
    assert_eq!(rum.version, services.version);
}

#[tokio::test]
async fn rum_is_absent_while_off() {
    let (services, _directory) = tests_support::services().await;
    tests_support::seed_user(&services, "operator", "a-long-password").await;
    let session = tests_support::signed_in(&services, "operator", "a-long-password").await;
    assert_eq!(handle(&services, Some(&session)).await.rum, None);
}

#[tokio::test]
async fn public_read_only_reveals_version_to_anonymous_callers() {
    let (services, _directory) = tests_support::services_with(|config| {
        config.webui.public_read_only = true;
    })
    .await;
    let anonymous = handle(&services, None).await;
    assert_eq!(anonymous.version, services.version);
    assert!(anonymous.public_read_only);
}

#[tokio::test]
async fn tracing_advertisement_stays_bound_to_startup_and_contains_no_export_settings() {
    let (services, _directory) = tests_support::services_with(|config| {
        config.webui.rum.enabled = true;
        config.webui.rum.organization = "example-org".into();
        config.webui.rum.client_token = "example-token".into();
        config.telemetry.tracing.enabled = true;
        config.telemetry.tracing.endpoint = "https://observe.example/api/default/v1/traces".into();
        config.telemetry.tracing.headers_file = Some("/private/telemetry-headers".into());
    })
    .await;
    assert!(handle(&services, None).await.rum.is_none());
    tests_support::seed_user(&services, "operator", "a-long-password").await;
    let session = tests_support::signed_in(&services, "operator", "a-long-password").await;
    let mut reloaded = (*services.config.current()).clone();
    reloaded.telemetry.tracing.enabled = false;
    services
        .config
        .apply(std::sync::Arc::new(reloaded))
        .unwrap_or_else(|error| unreachable!("{error}"));
    let rum = handle(&services, Some(&session))
        .await
        .rum
        .unwrap_or_else(|| unreachable!("signed in"));
    assert!(rum.tracing_enabled);
    let value = serde_json::to_string(&rum).unwrap_or_else(|error| unreachable!("{error}"));
    assert!(!value.contains("observe.example"));
    assert!(!value.contains("telemetry-headers"));
}
