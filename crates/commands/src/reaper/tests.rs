use flanforge_config::ConfigOverrides;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use flanforge_cli::{ReaperCommand, ReaperRunArgs};

use super::run_reaper_command;

fn command(delete: bool) -> ReaperCommand {
    ReaperCommand::Run(ReaperRunArgs { delete })
}

/// Serves one canned sweep report and returns the request it received.
async fn capture_one_request(listener: tokio::net::TcpListener) -> String {
    let (mut stream, _) = listener
        .accept()
        .await
        .unwrap_or_else(|error| unreachable!("accept: {error}"));
    let mut request = vec![0_u8; 4_096];
    let read = stream
        .read(&mut request)
        .await
        .unwrap_or_else(|error| unreachable!("read: {error}"));
    let body = r#"{"planned":[],"deleted":[],"skipped":[],"finished_at_unix":0}"#;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .await
        .unwrap_or_else(|error| unreachable!("write: {error}"));
    let _ = stream.shutdown().await;
    String::from_utf8_lossy(&request[..read]).into_owned()
}

async fn run_against_a_fake_service(delete: bool) -> String {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    let path = directory.path().join("config.toml");
    let state_dir = directory.path().join("state");
    std::fs::create_dir_all(&state_dir).unwrap_or_else(|error| unreachable!("fixture: {error}"));
    std::fs::write(
        &path,
        flanforge_config::STARTER_CONFIG
            .replace(
                r#"listen = "127.0.0.1:9843""#,
                &format!(r#"listen = "{address}""#),
            )
            .replace(
                r#"state_dir = "~/Library/Application Support/flanforge/state""#,
                &format!(r#"state_dir = "{}""#, state_dir.display()),
            ),
    )
    .unwrap_or_else(|error| unreachable!("fixture: {error}"));
    // The daemon writes this at startup; the CLI presents it on every call.
    flanforge_manager::ensure_operator_token(&state_dir)
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    let served = tokio::spawn(capture_one_request(listener));
    run_reaper_command(&path, command(delete), &ConfigOverrides::default())
        .await
        .unwrap_or_else(|error| unreachable!("reaper run: {error}"));
    served
        .await
        .unwrap_or_else(|error| unreachable!("join: {error}"))
}

#[tokio::test]
async fn reaper_run_requires_delete_to_delete() {
    let planned = run_against_a_fake_service(false).await;
    assert!(planned.starts_with("POST /v1/operator/reap "), "{planned}");
    assert!(planned.ends_with(r#"{"delete":false}"#), "{planned}");

    let deleting = run_against_a_fake_service(true).await;
    assert!(deleting.ends_with(r#"{"delete":true}"#), "{deleting}");
}
