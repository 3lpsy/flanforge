use std::str::FromStr;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigOverrideArgument {
    key: String,
    value: String,
}

impl ConfigOverrideArgument {
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl FromStr for ConfigOverrideArgument {
    type Err = String;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let (key, value) = input
            .split_once('=')
            .ok_or_else(|| "configuration override must be KEY=VALUE".to_owned())?;
        if key.is_empty()
            || key.len() > 192
            || key.split('.').any(|segment| {
                segment.is_empty()
                    || segment.len() > 64
                    || !segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            })
        {
            return Err("configuration override key is invalid".to_owned());
        }
        if value.len() > 65_536
            || value
                .bytes()
                .any(|byte| byte == 0 || byte.is_ascii_control())
        {
            return Err("configuration override value is invalid".to_owned());
        }
        Ok(Self {
            key: key.to_ascii_lowercase(),
            value: value.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests;
