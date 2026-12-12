use std::path::PathBuf;

use thiserror::Error;

use crate::ConfigLoadError;

/// Why a managed config was not applied. Any of these leaves the live file as
/// it was: the last good state stays in force.
#[derive(Debug, Error)]
pub enum ManagedConfigError {
    #[error("cannot read the managed config {}: {reason}", path.display())]
    Read { path: PathBuf, reason: String },
    #[error("managed config {} must be a regular file or a directory", path.display())]
    NotRegular { path: PathBuf },
    #[error("managed config file {} resolves outside its directory", path.display())]
    Outside { path: PathBuf },
    #[error("managed config file {} is writable by group or others", path.display())]
    Writable { path: PathBuf },
    #[error("managed config value {key} is not a finite number")]
    NotFinite { key: String },
    #[error("managed config exceeds 1 MiB")]
    TooLarge,
    #[error("managed config directory holds more than 64 files")]
    TooManyFiles,
    #[error("managed config directory holds no *.toml file")]
    Empty,
    #[error("managed config file {file} is not valid TOML: {reason}")]
    Toml { file: String, reason: String },
    #[error("managed config defines {key} more than once")]
    Duplicate { key: String },
    #[error("managed config needs [managed] mode = \"plan\" or \"managed\"")]
    Mode,
    #[error("managed config cannot define {key}")]
    Reserved { key: String },
    #[error("the live configuration's {key} cannot take the managed value")]
    Shape { key: String },
    #[error("managed config profile name {name} is invalid")]
    ProfileName { name: String },
    #[error("managed config changed while it was read")]
    Changing,
    #[error("the live configuration's [config_owned] table is malformed")]
    Ownership,
    #[error("the live configuration does not exist; only a start in managed mode creates it")]
    MissingLive,
    #[error("{0}")]
    Load(#[from] ConfigLoadError),
}
