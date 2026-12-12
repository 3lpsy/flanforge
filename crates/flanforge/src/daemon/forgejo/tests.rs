use std::os::unix::fs::PermissionsExt;

use flanforge_forgejo::RegistrationTokens;
use flanforge_identifiers::{ProfileName, RepositoryName};

use super::uncovered_profiles;

#[tokio::test]
async fn only_profiles_without_a_registration_token_are_named() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let mut config = (*flanforge_test_support::config(directory.path().to_path_buf())).clone();
    let base = flanforge_test_support::profile();
    for (name, repository) in [("covered-twin", "owner/project"), ("bare", "owner/other")] {
        let mut profile = base.clone();
        profile.repository = RepositoryName::new(repository)
            .unwrap_or_else(|error| unreachable!("fixture: {error}"));
        config.profiles.insert(
            ProfileName::new(name).unwrap_or_else(|error| unreachable!("fixture: {error}")),
            profile,
        );
    }
    let path = directory.path().join("registration-tokens.json");
    std::fs::write(
        &path,
        r#"{"owner/project": "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG"}"#,
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let tokens = RegistrationTokens::load(&path)
        .await
        .unwrap_or_else(|error| unreachable!("tokens: {error}"));

    let uncovered: Vec<&str> = uncovered_profiles(&config, &tokens)
        .into_iter()
        .map(ProfileName::as_str)
        .collect();
    assert_eq!(uncovered, ["bare"]);
}
