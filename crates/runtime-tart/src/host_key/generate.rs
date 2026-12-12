use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

use rand_core::OsRng;
use ssh_key::{Algorithm, LineEnding, PrivateKey};

use super::store::{KNOWN_HOSTS_FILE, MachineKey, PRIVATE_KEY_FILE, SHARE_DIRECTORY};

impl MachineKey {
    /// Writes a fresh key pair: the private half into the share the guest
    /// installs from, the public half into the pin. Nothing is read back.
    pub(super) fn create(&self, root: &Path) -> io::Result<()> {
        match fs::remove_dir_all(&self.directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        DirBuilder::new().recursive(true).mode(0o700).create(root)?;
        // Not recursive, so a directory that reappeared since the removal fails.
        DirBuilder::new().mode(0o700).create(&self.directory)?;
        let share = self.directory.join(SHARE_DIRECTORY);
        DirBuilder::new().mode(0o700).create(&share)?;
        let private =
            PrivateKey::random(&mut OsRng, Algorithm::Ed25519).map_err(io::Error::other)?;
        let encoded = private
            .to_openssh(LineEnding::LF)
            .map_err(io::Error::other)?;
        let public = private
            .public_key()
            .to_openssh()
            .map_err(io::Error::other)?;
        write_private(&share.join(PRIVATE_KEY_FILE), encoded.as_bytes())?;
        let pin = format!("{} {public}\n", self.alias);
        write_private(&self.directory.join(KNOWN_HOSTS_FILE), pin.as_bytes())?;
        fs::File::open(&self.directory)?.sync_all()
    }
}

/// Owner-only and never over an existing file, so no other account or earlier
/// writer shapes what the guest installs or the daemon trusts.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}
