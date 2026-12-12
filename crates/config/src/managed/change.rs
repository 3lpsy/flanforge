use std::fmt;

/// Values longer than this are cut in log lines; a plan is read, not parsed.
const MAX_VALUE_CHARS: usize = 160;

/// One reconcile step, as `plan` logs it and `managed` applies it.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A setting the managed config defines, written key by key.
    Setting {
        key: String,
        from: Option<toml::Value>,
        to: toml::Value,
    },
    /// No longer defined: the web UI owns it again, at its current value.
    ReleaseSetting {
        key: String,
    },
    CreateProfile {
        name: String,
    },
    /// A web UI profile of the same name; the managed table replaces it whole.
    AdoptProfile {
        name: String,
        fields: Vec<FieldChange>,
    },
    UpdateProfile {
        name: String,
        fields: Vec<FieldChange>,
    },
    /// Declared again while it was retiring.
    RestoreProfile {
        name: String,
    },
    /// No longer declared: new allocations are refused from now on.
    RetireProfile {
        name: String,
    },
    /// Retired and drained, so its table leaves the live file.
    RemoveProfile {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldChange {
    pub field: String,
    pub from: Option<toml::Value>,
    pub to: Option<toml::Value>,
}

impl Change {
    /// The dotted key the change touches, with no value: events carry this,
    /// since the read-only tier may show them.
    #[must_use]
    pub fn subject(&self) -> String {
        match self {
            Self::Setting { key, .. } | Self::ReleaseSetting { key } => key.clone(),
            Self::CreateProfile { name }
            | Self::AdoptProfile { name, .. }
            | Self::UpdateProfile { name, .. }
            | Self::RestoreProfile { name }
            | Self::RetireProfile { name }
            | Self::RemoveProfile { name } => format!("profiles.{name}"),
        }
    }

    /// One line per fact, field by field for profiles.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        match self {
            Self::Setting { key, from, to } => {
                vec![format!(
                    "setting {key}: {} -> {}",
                    shown(from.as_ref()),
                    shown(Some(to))
                )]
            }
            Self::ReleaseSetting { key } => {
                vec![format!(
                    "setting {key}: no longer defined, so no longer owned; its value stays"
                )]
            }
            Self::CreateProfile { name } => vec![format!("profile {name}: created")],
            Self::AdoptProfile { name, fields } => {
                let mut lines = vec![format!(
                    "profile {name}: adopted from the web UI, replaced whole"
                )];
                lines.extend(field_lines(name, fields));
                lines
            }
            Self::UpdateProfile { name, fields } => field_lines(name, fields),
            Self::RestoreProfile { name } => {
                vec![format!("profile {name}: declared again, removal cancelled")]
            }
            Self::RetireProfile { name } => vec![format!(
                "profile {name}: no longer declared; new allocations are refused and it is removed once its running allocations finish"
            )],
            Self::RemoveProfile { name } => {
                vec![format!("profile {name}: removed, no allocation is running")]
            }
        }
    }
}

impl fmt::Display for Change {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.lines().join("; "))
    }
}

fn field_lines(name: &str, fields: &[FieldChange]) -> Vec<String> {
    fields
        .iter()
        .map(|change| {
            format!(
                "profile {name}.{}: {} -> {}",
                change.field,
                shown(change.from.as_ref()),
                shown(change.to.as_ref())
            )
        })
        .collect()
}

fn shown(value: Option<&toml::Value>) -> String {
    let Some(value) = value else {
        return "unset".to_owned();
    };
    let text = value.to_string();
    if text.chars().count() <= MAX_VALUE_CHARS {
        return text;
    }
    let cut: String = text.chars().take(MAX_VALUE_CHARS).collect();
    format!("{cut}...")
}
