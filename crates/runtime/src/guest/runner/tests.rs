use super::private_runner_path;

#[test]
fn copied_runners_use_the_selected_home_and_refuse_unsafe_paths() {
    for home in ["/Users/prunner", "/home/prunner", "/Users/build user"] {
        let path = private_runner_path(&format!("Login banner\n{home}\n"))
            .unwrap_or_else(|error| unreachable!("home: {error}"));
        assert_eq!(
            path,
            std::path::Path::new(home).join(".local/lib/flanforge/forgejo-runner")
        );
    }
    for home in ["", "/", "relative", "/home/../root", "/home/user\0"] {
        assert!(private_runner_path(home).is_err(), "accepted {home:?}");
    }
}
