use std::os::unix::fs::PermissionsExt;

use flanforge_identifiers::VmName;

use super::HostKeyStore;

fn name(value: &str) -> VmName {
    VmName::new(value).unwrap_or_else(|error| unreachable!("{error}"))
}

fn mode(path: &std::path::Path) -> u32 {
    std::fs::metadata(path)
        .unwrap_or_else(|error| unreachable!("{}: {error}", path.display()))
        .permissions()
        .mode()
        & 0o777
}

fn pin(store: &HostKeyStore, machine: &VmName) -> String {
    let path = store.machine(machine).directory.join("known_hosts");
    std::fs::read_to_string(path).unwrap_or_else(|error| unreachable!("pin: {error}"))
}

/// The pin holds only the alias and the public half the daemon generated; the
/// private half sits alone in a share no other account can read.
#[tokio::test]
async fn a_created_key_is_private_and_pins_its_own_public_half() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let store = HostKeyStore::new(directory.path());
    let machine = name("ci-halogen-0123456789ab");
    let key = store
        .ensure_created(&machine)
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"));
    assert!(key.is_pinned());

    let root = directory
        .path()
        .join("tart/host-keys/ci-halogen-0123456789ab");
    assert_eq!(mode(&root), 0o700);
    assert_eq!(mode(&root.join("share")), 0o700);
    assert_eq!(mode(&root.join("share/ssh_host_ed25519_key")), 0o600);
    assert_eq!(mode(&root.join("known_hosts")), 0o600);
    let shared: Vec<_> = std::fs::read_dir(root.join("share"))
        .unwrap_or_else(|error| unreachable!("{error}"))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| unreachable!("{error}"))
                .file_name()
        })
        .collect();
    assert_eq!(shared, ["ssh_host_ed25519_key"]);

    let private = std::fs::read_to_string(root.join("share/ssh_host_ed25519_key"))
        .unwrap_or_else(|error| unreachable!("{error}"));
    let public = ssh_key::PrivateKey::from_openssh(&private)
        .unwrap_or_else(|error| unreachable!("{error}"))
        .public_key()
        .to_openssh()
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert_eq!(
        pin(&store, &machine),
        format!("flanforge-ci-halogen-0123456789ab {public}\n")
    );
    assert!(public.starts_with("ssh-ed25519 "));
}

/// Two machines never share a key, and a second boot of one name replaces what
/// an interrupted first boot left rather than trusting it.
#[tokio::test]
async fn every_machine_and_every_boot_gets_a_fresh_key() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let store = HostKeyStore::new(directory.path());
    let (first, second) = (name("ci-one"), name("ci-two"));
    for machine in [&first, &second] {
        store
            .ensure_created(machine)
            .await
            .unwrap_or_else(|error| unreachable!("create: {error}"));
    }
    let key_of = |pin: String| pin.split_whitespace().nth(2).map(str::to_owned);
    assert_ne!(key_of(pin(&store, &first)), key_of(pin(&store, &second)));

    let before = pin(&store, &first);
    let stale = store.machine(&first).directory.join("share/leftover");
    std::fs::write(&stale, b"x").unwrap_or_else(|error| unreachable!("{error}"));
    store
        .ensure_created(&first)
        .await
        .unwrap_or_else(|error| unreachable!("recreate: {error}"));
    assert_ne!(key_of(before), key_of(pin(&store, &first)));
    assert!(!stale.exists());
}

#[tokio::test]
async fn a_key_goes_with_its_machine_and_startup_clears_them_all() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let store = HostKeyStore::new(directory.path());
    let (first, second) = (name("ci-one"), name("ci-two"));
    for machine in [&first, &second] {
        store
            .ensure_created(machine)
            .await
            .unwrap_or_else(|error| unreachable!("create: {error}"));
    }
    store
        .ensure_removed(&first)
        .await
        .unwrap_or_else(|error| unreachable!("remove: {error}"));
    assert!(!store.machine(&first).is_pinned());
    assert!(store.machine(&second).is_pinned());
    // Removing what is already gone is not an error.
    store
        .ensure_removed(&first)
        .await
        .unwrap_or_else(|error| unreachable!("remove again: {error}"));

    store
        .ensure_all_removed()
        .await
        .unwrap_or_else(|error| unreachable!("remove all: {error}"));
    assert!(!directory.path().join("tart/host-keys").exists());
    store
        .ensure_all_removed()
        .await
        .unwrap_or_else(|error| unreachable!("remove all again: {error}"));
}

/// The share goes to `tart run` read-only under its own tag, and a session to
/// the machine accepts only the pinned key under the machine's own alias.
#[tokio::test]
async fn the_share_is_read_only_and_the_session_is_pinned_to_the_machine() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let store = HostKeyStore::new(directory.path());
    let key = store.machine(&name("ci-one"));
    let share = directory.path().join("tart/host-keys/ci-one/share");
    assert_eq!(
        key.dir_argument()
            .unwrap_or_else(|error| unreachable!("{error}")),
        format!("--dir={}:ro,tag=flanforge-host-key", share.display())
    );
    let session = key
        .session("192.0.2.10")
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(session.is_allocation_pinned());
    assert!(key.session("not-an-address").is_err());

    // Tart splits the value on ':', so such a path cannot be passed safely.
    let colon = HostKeyStore::new(&directory.path().join("a:b")).machine(&name("ci-one"));
    assert!(colon.dir_argument().is_err());
}
