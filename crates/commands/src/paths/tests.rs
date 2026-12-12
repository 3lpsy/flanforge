use super::*;

#[test]
fn generated_paths_reject_relative_and_other_user_forms() {
    let selected = PathBuf::from("/private/flanforge/config.toml");
    assert_eq!(
        generated_config_path(None, &selected)
            .unwrap_or_else(|error| unreachable!("path: {error}")),
        selected
    );
    for rejected in [
        "config.toml",
        "~someone/config.toml",
        "/private/../config.toml",
    ] {
        assert!(
            generated_config_path(Some(PathBuf::from(rejected)), &selected).is_err(),
            "accepted {rejected}"
        );
    }
}

#[test]
fn explicit_non_tilde_paths_are_preserved() {
    let relative = PathBuf::from("config.toml");
    assert_eq!(
        expand_cli_home(&relative).unwrap_or_else(|error| unreachable!("path: {error}")),
        relative
    );
}

#[test]
fn cli_config_path_overrides_environment_and_environment_overrides_default() {
    let environment = PathBuf::from("/from/environment.toml");
    assert_eq!(
        selected_config_path_from(None, Some(environment.clone()))
            .unwrap_or_else(|error| unreachable!("path: {error}")),
        environment
    );
    assert_eq!(
        selected_config_path_from(
            Some(PathBuf::from("/from/cli.toml")),
            Some(PathBuf::from("/from/environment.toml")),
        )
        .unwrap_or_else(|error| unreachable!("path: {error}")),
        PathBuf::from("/from/cli.toml")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_defaults_to_the_system_configuration() {
    assert_eq!(
        flanforge_paths::default_config_path()
            .unwrap_or_else(|error| unreachable!("path: {error}")),
        PathBuf::from("/etc/flanforge/config.toml")
    );
}
