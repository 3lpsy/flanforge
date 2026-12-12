//! Health, the embedded UI with its policy and pinned SDK, and RUM off for a signed-in caller.
use crate::run::Context;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SDK_PIN: &str = include_str!("../../../../webui/rum/rum-sdk.toml");
const USERNAME: &str = "runtime-check";
// RUM off means no telemetry origin joins connect-src.
const POLICY: [&str; 3] = [
    "script-src 'self' 'wasm-unsafe-eval';",
    "connect-src 'self';",
    "frame-ancestors 'none';",
];
const ASSETS: [(&str, &str); 5] = [
    ("style.css", "text/css"),
    ("bootstrap.js", "text/javascript"),
    ("favicon.svg", "image/svg+xml"),
    ("flanforge-webui.js", "text/javascript"),
    ("flanforge-webui_bg.wasm", "application/wasm"),
];

pub async fn health(context: &Context<'_>) -> Result<(), String> {
    let health = context.get("/healthz", None).await?.json()?;
    if health != json!({"status": "ok", "version": VERSION}) {
        return Err(format!("/healthz is not version {VERSION}: {health}"));
    }
    // A private deployment shows an anonymous caller no version.
    let meta = context.get("/api/v1/meta", None).await?.json()?;
    if meta.get("version").and_then(Value::as_str) != Some("") || !is_null(&meta, "user") {
        return Err(format!(
            "/api/v1/meta exposes the service anonymously: {meta}"
        ));
    }
    Ok(())
}

pub async fn ui(context: &Context<'_>) -> Result<(), String> {
    let index = context.get("/ui/", None).await?;
    index.ensure_type("text/html")?;
    let policy = index
        .header("content-security-policy")
        .ok_or("/ui/ sends no Content-Security-Policy")?;
    if let Some(missing) = POLICY.iter().find(|directive| !policy.contains(*directive)) {
        return Err(format!("the UI policy lacks `{missing}`: {policy}"));
    }
    let html = String::from_utf8_lossy(&index.body);
    for (asset, kind) in ASSETS {
        if !asset.starts_with("flanforge-webui") && !html.contains(&format!("\"/ui/{asset}\"")) {
            return Err(format!("index.html does not load /ui/{asset}"));
        }
        let reply = context.get(&format!("/ui/{asset}"), None).await?;
        reply.ensure_type(kind)?;
        if kind == "application/wasm" && !reply.body.starts_with(b"\0asm") {
            return Err(format!("{asset} is not WebAssembly"));
        }
    }
    for (asset, key) in [
        ("vendor/openobserve-rum.js", "bundle_sha256"),
        ("vendor/openobserve-rum-LICENSE", "license_sha256"),
    ] {
        let pin = pinned(key)?;
        let served = context.get(&format!("/ui/{asset}"), None).await?;
        if hex(&Sha256::digest(&served.body)) != pin {
            return Err(format!("/ui/{asset} differs from its {key} pin"));
        }
    }
    Ok(())
}

/// Signs in with an account the candidate's own CLI created and reads the bootstrap document.
pub async fn rum_off(context: &Context<'_>) -> Result<(), String> {
    let password = format!("{USERNAME}-{}", std::process::id());
    context.daemon.add_user(USERNAME, &password).await?;
    let login = json!({"username": USERNAME, "password": password});
    let session = context.send("/api/v1/session", None, Some(&login)).await?;
    if session.status != 204 {
        return Err(format!("signing in answered {}", session.status));
    }
    let cookie = session
        .header("set-cookie")
        .and_then(|value| value.split(';').next())
        .filter(|pair| pair.starts_with("flanforge_session="))
        .ok_or("signing in set no session cookie")?
        .to_owned();
    let meta = context.get("/api/v1/meta", Some(&cookie)).await?.json()?;
    let user = meta.pointer("/user/username").and_then(Value::as_str);
    if user != Some(USERNAME) || meta.get("version").and_then(Value::as_str) != Some(VERSION) {
        return Err(format!(
            "/api/v1/meta does not show the signed-in {USERNAME}: {meta}"
        ));
    }
    if !is_null(&meta, "rum") {
        return Err("RUM settings reach a signed-in caller of an unconfigured daemon".into());
    }
    Ok(())
}

fn is_null(document: &Value, key: &str) -> bool {
    document.get(key).is_none_or(Value::is_null)
}

fn pinned(key: &str) -> Result<String, String> {
    SDK_PIN
        .lines()
        .find_map(|line| {
            line.strip_prefix(&format!("{key} = \""))?
                .strip_suffix('"')
                .map(str::to_owned)
        })
        .ok_or(format!("rum-sdk.toml pins no {key}"))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}
