use std::{
    io,
    net::IpAddr,
    path::{Path, PathBuf},
};

use flanforge_identifiers::VmName;
use flanforge_manager::WorkerError;
use flanforge_runtime::GuestSession;

/// The virtiofs tag the template's boot job mounts. A tag of its own keeps the
/// share out of the automount every account can read under `/Volumes`.
pub(crate) const SHARE_TAG: &str = "flanforge-host-key";
/// The one file the share carries; the guest derives the public half itself.
pub(crate) const PRIVATE_KEY_FILE: &str = "ssh_host_ed25519_key";
pub(super) const SHARE_DIRECTORY: &str = "share";
pub(super) const KNOWN_HOSTS_FILE: &str = "known_hosts";

/// Per-machine SSH host keys under the daemon's state directory. The daemon
/// pins the key it generated, so trust never rests on what a guest reports.
#[derive(Clone, Debug)]
pub(crate) struct HostKeyStore {
    root: PathBuf,
}

/// One machine's directory: the pin, and the share its guest installs from.
/// Keyed by machine name, so a hot machine keeps its key across jobs.
#[derive(Clone, Debug)]
pub(crate) struct MachineKey {
    pub(super) directory: PathBuf,
    pub(super) alias: String,
}

impl HostKeyStore {
    pub(crate) fn new(state_dir: &Path) -> Self {
        Self {
            root: state_dir.join("tart").join("host-keys"),
        }
    }

    pub(crate) fn machine(&self, name: &VmName) -> MachineKey {
        MachineKey {
            directory: self.root.join(name.as_str()),
            alias: format!("flanforge-{name}"),
        }
    }

    /// Generates a fresh key for a machine about to boot, replacing whatever an
    /// interrupted boot of the same name left behind.
    pub(crate) async fn ensure_created(&self, name: &VmName) -> Result<MachineKey, WorkerError> {
        let key = self.machine(name);
        let (root, created) = (self.root.clone(), key.clone());
        tokio::task::spawn_blocking(move || created.create(&root))
            .await
            .map_err(|_| WorkerError::new("the host-key generation task failed"))?
            .map_err(|error| {
                WorkerError::new(format!("cannot create the guest host key: {error}"))
            })?;
        Ok(key)
    }

    /// Removes one machine's key with the machine.
    pub(crate) async fn ensure_removed(&self, name: &VmName) -> Result<(), WorkerError> {
        ensure_absent(self.machine(name).directory).await
    }

    /// Removes every machine's key. Startup only: no machine from before a
    /// restart is reused, because the pool's processes died with the daemon.
    pub(crate) async fn ensure_all_removed(&self) -> Result<(), WorkerError> {
        ensure_absent(self.root.clone()).await
    }
}

impl MachineKey {
    /// `tart run`'s read-only share, under a tag no guest automounts. Tart
    /// splits the value on `:`, so a path holding one is refused.
    pub(crate) fn dir_argument(&self) -> Result<String, WorkerError> {
        let share = self.directory.join(SHARE_DIRECTORY);
        let share = share
            .to_str()
            .filter(|path| !path.contains(':'))
            .ok_or_else(|| {
                WorkerError::new("the host-key share path cannot be passed to tart run")
            })?;
        Ok(format!("--dir={share}:ro,tag={SHARE_TAG}"))
    }

    /// Whether the pin exists. A machine without one is never trusted.
    pub(crate) fn is_pinned(&self) -> bool {
        self.directory.join(KNOWN_HOSTS_FILE).is_file()
    }

    /// A session that accepts only this machine's generated key, so a guest
    /// still presenting the template's shared key fails closed.
    pub(crate) fn session(&self, address: &str) -> Result<GuestSession, WorkerError> {
        let address: IpAddr = address
            .parse()
            .map_err(|_| WorkerError::new("guest IP address is structurally invalid"))?;
        GuestSession::allocation_pinned(
            address,
            self.directory.join(KNOWN_HOSTS_FILE),
            self.alias.clone(),
        )
    }
}

async fn ensure_absent(directory: PathBuf) -> Result<(), WorkerError> {
    match tokio::fs::remove_dir_all(&directory).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(WorkerError::new(format!(
            "cannot remove the guest host key at {}: {error}",
            directory.display()
        ))),
    }
}
