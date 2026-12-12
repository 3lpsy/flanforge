use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Telemetry {
    pub tracing: TracingSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TracingSettings {
    pub enabled: bool,
    pub endpoint: String,
    pub headers_file: Option<PathBuf>,
    pub sample_rate: f64,
    pub service_name: String,
    pub environment: String,
}

impl Default for TracingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint: String::new(),
            headers_file: None,
            sample_rate: 0.1,
            service_name: "flanforge".into(),
            environment: "production".into(),
        }
    }
}

impl TracingSettings {
    /// The startup line. It names neither the endpoint nor a header.
    #[must_use]
    pub fn describe(&self) -> String {
        if self.enabled {
            format!(
                "on, service {}, environment {}, sample rate {}",
                self.service_name, self.environment, self.sample_rate
            )
        } else {
            "off".to_owned()
        }
    }

    /// # Errors
    /// Returns the named unsafe export setting without exposing its value.
    pub fn ensure_valid(&self) -> Result<(), super::super::ConfigError> {
        use super::super::ConfigError;
        if !self.enabled {
            return Ok(());
        }
        let endpoint = url::Url::parse(&self.endpoint).map_err(|_| ConfigError::UnsafeValue {
            field: "telemetry.tracing.endpoint",
        })?;
        if endpoint.scheme() != "https"
            || endpoint.host_str().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || self.endpoint.chars().any(char::is_whitespace)
        {
            return Err(ConfigError::UnsafeValue {
                field: "telemetry.tracing.endpoint",
            });
        }
        if !self.sample_rate.is_finite() || !(0.0..=1.0).contains(&self.sample_rate) {
            return Err(ConfigError::OutOfRange {
                field: "telemetry.tracing.sample_rate",
            });
        }
        for (field, value) in [
            ("telemetry.tracing.service_name", &self.service_name),
            ("telemetry.tracing.environment", &self.environment),
        ] {
            if value.is_empty()
                || value.len() > 64
                || !value
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            {
                return Err(ConfigError::UnsafeValue { field });
            }
        }
        if let Some(path) = &self.headers_file {
            super::super::validate::ensure_path("telemetry.tracing.headers_file", path)?;
        }
        Ok(())
    }
}
