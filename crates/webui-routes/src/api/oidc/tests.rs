use super::*;

/// The success redirect must carry both cookies: the minted session and
/// the state clear. An insert-style header write loses the first one.
#[test]
fn the_login_redirect_sets_the_session_and_clears_the_state() {
    let response = login_succeeded_response("token-1", 60, true);
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let cookies: Vec<&str> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();
    assert_eq!(cookies.len(), 2, "{cookies:?}");
    assert!(
        cookies
            .iter()
            .any(|c| c.starts_with("flanforge_session=token-1"))
    );
    assert!(
        cookies
            .iter()
            .any(|c| c.starts_with("flanforge_oidc_state=;"))
    );
}
