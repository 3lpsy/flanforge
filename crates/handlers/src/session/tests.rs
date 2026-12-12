use flanforge_wire::LoginRequest;

use super::*;
use crate::{WebuiFault, tests_support};

#[tokio::test]
async fn login_issues_a_session_and_logout_retires_it() {
    let (services, _directory) = tests_support::services().await;
    tests_support::seed_user(&services, "dev", "a-long-password").await;

    let issued = login(
        &services,
        &LoginRequest {
            username: "dev".to_owned(),
            password: "a-long-password".to_owned(),
        },
    )
    .await
    .unwrap_or_else(|error| unreachable!("login: {error}"));
    assert_eq!(issued.user.username, "dev");
    assert!(
        services
            .sessions
            .resolve(&issued.token.token_hash)
            .await
            .unwrap_or_else(|error| unreachable!("resolve: {error}"))
            .is_some()
    );

    logout(&services, std::slice::from_ref(&issued.token.token_hash))
        .await
        .unwrap_or_else(|error| unreachable!("logout: {error}"));
    assert!(
        services
            .sessions
            .resolve(&issued.token.token_hash)
            .await
            .unwrap_or_else(|error| unreachable!("resolve: {error}"))
            .is_none()
    );
}

#[tokio::test]
async fn every_login_failure_is_the_same_refusal() {
    let (services, _directory) = tests_support::services().await;
    tests_support::seed_user(&services, "dev", "a-long-password").await;

    for (username, password) in [("dev", "wrong"), ("nobody", "a-long-password")] {
        let refused = login(
            &services,
            &LoginRequest {
                username: username.to_owned(),
                password: password.to_owned(),
            },
        )
        .await;
        assert!(
            matches!(refused, Err(WebuiFault::Unauthenticated)),
            "{username}"
        );
    }
}

#[tokio::test]
async fn disabled_authdb_refuses_password_login_outright() {
    let (services, _directory) = tests_support::services_with(|config| {
        config.webui.authdb.enabled = false;
    })
    .await;
    let refused = login(
        &services,
        &LoginRequest {
            username: "dev".to_owned(),
            password: "a-long-password".to_owned(),
        },
    )
    .await;
    assert!(matches!(refused, Err(WebuiFault::Conflict(_))));
}

#[test]
fn an_oidc_identity_needs_a_listed_subject_or_group() {
    let identity = flanforge_webui_auth::oidc::VerifiedIdentity {
        subject: "subject-1".to_owned(),
        preferred_username: "dev".to_owned(),
        groups: vec!["admin".to_owned()],
    };
    let mut config = flanforge_config_model::WebuiOidcConfig::default();
    assert!(matches!(
        oidc::ensure_admitted(&config, &identity),
        Err(WebuiFault::Unauthenticated)
    ));
    config.allowed_groups = vec!["admin".to_owned()];
    assert!(oidc::ensure_admitted(&config, &identity).is_ok());
}

#[tokio::test]
async fn a_spent_login_budget_refuses_even_the_right_password_until_cleared() {
    let (services, _directory) = tests_support::services().await;
    tests_support::seed_user(&services, "dev", "a-long-password").await;
    for _ in 0..10 {
        assert!(services.login_throttle.ensure_attempt("dev").is_ok());
    }
    let request = LoginRequest {
        username: "dev".to_owned(),
        password: "a-long-password".to_owned(),
    };
    assert!(matches!(
        login(&services, &request).await,
        Err(WebuiFault::Unauthenticated)
    ));

    services.login_throttle.clear("dev");
    let issued = login(&services, &request)
        .await
        .unwrap_or_else(|error| unreachable!("login: {error}"));
    assert_eq!(issued.user.username, "dev");
}
