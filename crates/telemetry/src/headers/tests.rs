use std::{
    fs,
    os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink},
    sync::mpsc,
    time::Duration,
};

fn fixture<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

#[test]
fn fifo_is_rejected_without_waiting_for_a_writer() {
    let temporary = fixture(tempfile::tempdir());
    let path = temporary.path().join("headers");
    fixture(rustix::fs::mkfifoat(
        rustix::fs::CWD,
        &path,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    ));
    let (sent, received) = mpsc::channel();
    let input = path.clone();
    let reader = std::thread::spawn(move || fixture(sent.send(super::read(Some(&input)))));
    let result = received.recv_timeout(Duration::from_secs(1));
    // Release a regressed blocking reader before failing, so the test cannot strand it.
    let _release = fixture(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path),
    );
    reader
        .join()
        .unwrap_or_else(|_| unreachable!("reader panicked"));
    assert!(fixture(result).is_err());
}

#[test]
fn projected_links_keep_opened_descriptor_permission_and_size_checks() {
    let temporary = fixture(tempfile::tempdir());
    let root = temporary.path();
    fixture(fs::create_dir(root.join("generation")));
    let actual = root.join("generation/headers.json");
    fixture(fs::write(&actual, br#"{"Authorization":"Bearer secret"}"#));
    fixture(fs::set_permissions(
        &actual,
        fs::Permissions::from_mode(0o440),
    ));
    fixture(symlink("generation", root.join("..data")));
    fixture(symlink("..data/headers.json", root.join("headers.json")));
    let projected = root.join("headers.json");
    let headers = fixture(super::read(Some(&projected)));
    assert!(headers["authorization"].is_sensitive());
    fixture(fs::set_permissions(
        &actual,
        fs::Permissions::from_mode(0o444),
    ));
    assert!(super::read(Some(&projected)).is_err());
    fixture(fs::set_permissions(
        &actual,
        fs::Permissions::from_mode(0o600),
    ));
    fixture(fs::write(&actual, vec![b' '; 8193]));
    assert!(super::read(Some(&projected)).is_err());
}
