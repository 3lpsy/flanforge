use std::{path::Path, time::Duration};

use anyhow::{Result, ensure};
use flanforge_cli::{UpdateCommand, UpdateVersionArgs};
use flanforge_config::ConfigOverrides;
use flanforge_wire::{HostUpdateAccepted, HostUpdateCheck, HostUpdateInstall, HostUpdateStatus};
use reqwest::Method;

use super::client::{NO_BODY, OperatorClient};

const STATUS: &str = "/v1/operator/updates/status";
// The install downloads the release before it answers.
const INSTALL_TIMEOUT: Duration = Duration::from_mins(15);
// Draining, the shutdown grace and a fresh start all fit inside this.
const RESTART_WAIT: Duration = Duration::from_mins(5);

/// Reports, checks or installs a signed release over the host-only operator surface.
///
/// # Errors
///
/// Returns an error for an invalid version, an unreachable service, a refusal, or a restart
/// that does not come back on the requested version.
pub async fn run_update_command(
    path: &Path,
    command: UpdateCommand,
    overrides: &ConfigOverrides,
) -> Result<()> {
    let client = OperatorClient::open(path, overrides).await?;
    match command {
        UpdateCommand::Status => print(&status(&client).await?),
        UpdateCommand::Check(arguments) => print(&check(&client, &arguments).await?),
        UpdateCommand::Install(arguments) => install(&client, &arguments).await,
    }
}

async fn status(client: &OperatorClient) -> Result<HostUpdateStatus> {
    client.send(Method::GET, STATUS, NO_BODY).await
}

async fn check(client: &OperatorClient, arguments: &UpdateVersionArgs) -> Result<HostUpdateStatus> {
    flanforge_update::ensure_release_version(&arguments.version)?;
    client
        .send(
            Method::POST,
            "/v1/operator/updates/check",
            Some(HostUpdateCheck {
                version: arguments.version.clone(),
                allow_downgrade: arguments.allow_downgrade,
            }),
        )
        .await
}

async fn install(client: &OperatorClient, arguments: &UpdateVersionArgs) -> Result<()> {
    let version = arguments.version.as_str();
    let checked = check(client, arguments).await?;
    if checked.current_version == version {
        println!("FlanForge {version} is already running");
        return Ok(());
    }
    let release_id = ensure_selection(&checked, version)?;
    // Sent once: a dropped answer may follow a successful restart, so the wait decides.
    match client
        .send_within::<_, HostUpdateAccepted>(
            Method::POST,
            "/v1/operator/updates/install",
            Some(HostUpdateInstall { release_id }),
            INSTALL_TIMEOUT,
        )
        .await
    {
        Ok(accepted) => ensure!(
            accepted.version == version && accepted.status == "restarting",
            "the service acknowledged another install; read `flanforged update status`"
        ),
        Err(error) if error.to_string().contains("cannot reach the service") => {
            tracing::warn!("the install answer was lost; waiting for the restart");
        }
        Err(error) => return Err(error),
    }
    wait_for_version(client, version).await?;
    println!("FlanForge {version} is running");
    Ok(())
}

/// The selection must be exactly the requested release, and nothing may block it.
pub(crate) fn ensure_selection(status: &HostUpdateStatus, version: &str) -> Result<String> {
    ensure!(
        status.available && status.version.as_deref() == Some(version),
        "the service selected no release {version}; nothing was installed"
    );
    ensure!(
        status.blocked.is_empty(),
        "the update is blocked: {}",
        status.blocked.join("; ")
    );
    status
        .release_id
        .clone()
        .ok_or_else(|| anyhow::anyhow!("the checked release has no identity"))
}

async fn wait_for_version(client: &OperatorClient, version: &str) -> Result<()> {
    let waiting = async {
        loop {
            // Refusals while the daemon restarts are expected; only a recorded failure ends it.
            if let Ok(current) = status(client).await {
                if let Some(last) = &current.last_update {
                    ensure!(
                        !(last.version == version && last.phase == "failed"),
                        "the update failed: {}",
                        last.message
                    );
                }
                if current.current_version == version {
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    };
    tokio::time::timeout(RESTART_WAIT, waiting)
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "FlanForge {version} did not answer in time; read `flanforged update status`"
            )
        })?
}

fn print(status: &HostUpdateStatus) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(status)?);
    Ok(())
}
