//! Line rules that refuse any build input able to compile RUM in, turn it on or carry its values.
//! Patterns match case-insensitively, one line at a time, like `git grep -iE`.
// Paths compare case-sensitively, as git pathspecs do.
#![allow(clippy::case_sensitive_file_extension_comparisons)]
use regex::Regex;

const QUOTE: &str = r#"["']?"#;
const ASSIGN: &str = r#"["']?[[:space:]]*(:=|=|:)[[:space:]]*["']?"#;
// Any value but a literal false counts as on, so a value a pipeline fills in cannot slip through.
const NOT_FALSE: &str =
    r#"([^f"'[:space:]]|f[^a]|fa[^l]|fal[^s]|fals[^e]|false[^"'[:space:],;}#\\])"#;
const ENV: &str = "FLANFORGE__WEBUI__RUM__";
const VALUES: &str = "(ORGANIZATION|CLIENT_TOKEN|SITE)";

pub const WORD: &str = r"(^|[^a-z])rum([^a-z]|$)";
pub const COMPILED_IN: &str =
    r#"env![[:space:]]*\([[:space:]]*"([^"]*[^a-z"])?rum([^a-z"][^"]*)?""#;
pub const DOCKER_ARG: &str = r"^[[:space:]]*(arg|env)[[:space:]].*(^|[^a-z])rum([^a-z]|$)";
pub const FEATURE: &str =
    r"^[[:space:]]*(rum|[a-z0-9_-]*[-_]rum)([-_][a-z0-9_-]*)?[[:space:]]*=[[:space:]]*\[";

pub fn cfg_flag() -> String {
    format!(r"--cfg[[:space:]=]*{QUOTE}([a-z0-9_]*_)?rum")
}
pub fn env_on() -> String {
    format!("{ENV}ENABLED{ASSIGN}{NOT_FALSE}")
}
pub fn env_value() -> String {
    format!(r#"{ENV}{VALUES}{ASSIGN}[^"'[:space:]$-]"#)
}
pub fn set_on() -> String {
    format!(r"--set[[:space:]=]+{QUOTE}webui\.rum\.enabled={NOT_FALSE}")
}
pub fn set_value() -> String {
    format!(
        r#"--set[[:space:]=]+{QUOTE}webui\.rum\.(organization|client_token|site)=[^"'[:space:]$-]"#
    )
}

/// Tracked paths a rule reads, as git pathspec globs select them (`*` also crosses `/`).
#[derive(Clone, Copy)]
pub enum Scope {
    Rust,
    BuildScripts,
    Dockerfiles,
    CfgCarriers,
    Manifests,
    Shipped,
}

impl Scope {
    pub fn is_covering(self, path: &str) -> bool {
        let dockerfile = path.contains("Dockerfile") || path.contains("Containerfile");
        match self {
            Self::Rust => path.ends_with(".rs"),
            Self::BuildScripts => path.ends_with("build.rs"),
            Self::Dockerfiles => dockerfile,
            Self::CfgCarriers => {
                path == "justfile"
                    || path.ends_with(".sh")
                    || dockerfile
                    || [".cargo/", ".forgejo/", ".github/"]
                        .iter()
                        .any(|dir| path.starts_with(dir))
            }
            Self::Manifests => path.ends_with("Cargo.toml"),
            Self::Shipped => {
                path == "justfile"
                    || path.starts_with(".forgejo/")
                    || path.starts_with(".github/")
                    || dockerfile
                    || path.contains("example")
                    || (path.contains("compose")
                        && (path.ends_with(".yml") || path.ends_with(".yaml")))
            }
        }
    }
}

pub struct Rule {
    pub why: &'static str,
    pub scope: Scope,
    pattern: Regex,
}

impl Rule {
    fn new(why: &'static str, scope: Scope, pattern: &str) -> Result<Self, regex::Error> {
        Ok(Self {
            why,
            scope,
            pattern: insensitive(pattern)?,
        })
    }

    pub fn is_refused(&self, line: &str) -> bool {
        self.pattern.is_match(line)
    }
}

pub fn insensitive(pattern: &str) -> Result<Regex, regex::Error> {
    Regex::new(&format!("(?i){pattern}"))
}

pub fn rules() -> Result<Vec<Rule>, regex::Error> {
    use Scope::{BuildScripts, CfgCarriers, Dockerfiles, Manifests, Rust, Shipped};
    Ok(vec![
        Rule::new("env! or option_env! names a RUM key", Rust, COMPILED_IN)?,
        Rule::new("a build script reads RUM", BuildScripts, WORD)?,
        Rule::new("a Dockerfile ARG or ENV names RUM", Dockerfiles, DOCKER_ARG)?,
        Rule::new("a --cfg flag names RUM", CfgCarriers, &cfg_flag())?,
        Rule::new("a cargo feature names RUM", Manifests, FEATURE)?,
        Rule::new("a shipped file turns RUM on", Shipped, &env_on())?,
        Rule::new("a shipped file carries a RUM value", Shipped, &env_value())?,
        Rule::new("a shipped file turns RUM on", Shipped, &set_on())?,
        Rule::new("a shipped file carries a RUM value", Shipped, &set_value())?,
    ])
}

/// Lines as a rule reads them; a Dockerfile's continuation lines join first, so a variable on a
/// later line of one ARG or ENV is still seen.
pub fn lines(scope: Scope, text: &str) -> Vec<String> {
    if !matches!(scope, Scope::Dockerfiles) {
        return text.lines().map(str::to_owned).collect();
    }
    let mut joined = Vec::new();
    let mut pending = String::new();
    for line in text.lines() {
        if let Some(start) = line.trim_end().strip_suffix('\\') {
            pending.push_str(start);
            pending.push(' ');
        } else {
            joined.push(std::mem::take(&mut pending) + line);
        }
    }
    if !pending.is_empty() {
        joined.push(pending);
    }
    joined
}
