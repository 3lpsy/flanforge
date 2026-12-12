use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
};

use anyhow::{Context, Result};
use flanforge_config_model::Config;
use flanforge_manager::{AllocationManager, ConfigHandle};
use flanforge_provisioning_routes::ProvisioningToken;
use flanforge_router::{
    BoundedListener, build_operator_router, build_provisioning_router, build_router,
    build_update_router, build_webui_router, with_peer_info, with_tracing,
};
use flanforge_routes::{AppState, OperatorState, UpdateState};
use flanforge_store::{BroadcastEventSink, EventSink};
use flanforge_updater::UpdateController;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use super::{
    open::open_webui_oidc,
    run::{HEAD_TIMEOUT, MAX_CONNECTIONS},
};

/// What the webui's config-edit path needs from the daemon's wiring.
pub(super) struct WebuiPlumbing {
    pub(super) events: Arc<dyn EventSink>,
    pub(super) config_path: std::path::PathBuf,
    pub(super) reload_now: Arc<tokio::sync::Notify>,
    /// Whether trace export is on: each surface then gets its server span.
    pub(super) is_tracing: bool,
}

/// Composes the public router and starts the operator surface on whichever
/// listener the listen address calls for.
#[allow(clippy::too_many_arguments)]
pub(super) async fn build_surfaces(
    config: &Config,
    handle: &Arc<ConfigHandle>,
    manager: &AllocationManager,
    operator_token: String,
    updates: &UpdateController,
    state: AppState,
    connection: &sea_orm::DatabaseConnection,
    event_feed: Arc<BroadcastEventSink>,
    plumbing: WebuiPlumbing,
    shutdown: &CancellationToken,
) -> Result<axum::Router> {
    let users = flanforge_orm::UserService::new(connection.clone());
    if let Some(path) = &config.webui.authdb.initial_admin_password_file {
        super::bootstrap::ensure_initial_admin(&users, path).await?;
    }
    let operator = build_operator_router(
        OperatorState::new(
            manager.clone(),
            config.server.listen,
            operator_token,
            users.clone(),
            flanforge_orm::SessionService::new(connection.clone()),
        )
        .with_updates(updates.clone()),
        config.server.request_body_limit_bytes,
    );
    let mut application = build_router(state, config.server.request_body_limit_bytes);
    if let Some(token_file) = updates.token_file() {
        application = application.merge(build_update_router(
            UpdateState::new(updates.clone(), token_file.to_path_buf()),
            config.server.request_body_limit_bytes,
        ));
        tracing::info!("update API enabled at /v1/host/updates behind its bearer credential");
    }
    let provisioning_token = read_provisioning_token(config).await?;
    if config.webui.enabled || provisioning_token.is_some() {
        let services = flanforge_handlers::WebuiServices {
            users,
            sessions: flanforge_orm::SessionService::new(connection.clone()),
            history: flanforge_orm::HistoryService::new(connection.clone()),
            manager: manager.clone(),
            config: Arc::clone(handle),
            event_feed,
            oidc: open_webui_oidc(config).await?,
            login_throttle: Arc::default(),
            events: plumbing.events,
            config_path: plumbing.config_path,
            reload_now: plumbing.reload_now,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        if let Some(token) = provisioning_token {
            application = application.merge(build_provisioning_router(
                services.clone(),
                token,
                config.webui.request_body_limit_bytes,
            ));
            tracing::info!("provisioning API enabled at /v1/provisioning");
        }
        // The browser surface rides the public router behind its own session
        // auth; the webui branch carries its own, larger body limit.
        if config.webui.enabled {
            application = application.merge(build_webui_router(
                services,
                config.webui.request_body_limit_bytes,
                config.webui.dev_dist_dir.clone(),
            ));
            tracing::info!(
                public_read_only = config.webui.public_read_only,
                authdb = config.webui.authdb.enabled,
                oidc = config.webui.oidc.enabled,
                "web UI enabled at /ui"
            );
            tracing::info!("{}", config.webui.rum);
        }
    }
    let is_tracing = plumbing.is_tracing;
    let operator = with_tracing(operator, is_tracing);
    let application = with_tracing(application, is_tracing);
    if let Some(operator_listener) = bind_operator_listener(config.server.listen).await? {
        serve_operator(operator_listener, operator, shutdown.clone());
        return Ok(application);
    }
    // A loopback listen address shares its socket with the public surface, so
    // the operator routes stand on their own credential, not on the transport.
    Ok(application.merge(operator))
}

/// The provisioning API's credential file, when configured. A configured file
/// that is missing or unsafe stops the start rather than serving a surface
/// nobody can use.
async fn read_provisioning_token(config: &Config) -> Result<Option<ProvisioningToken>> {
    let Some(path) = &config.server.provisioning_token_file else {
        return Ok(None);
    };
    flanforge_forgejo::read_secret_file(path)
        .await
        .with_context(|| {
            format!(
                "server.provisioning_token_file {} must be a private file holding 20 to 512 printable characters",
                path.display()
            )
        })?;
    Ok(Some(ProvisioningToken::new(path.clone())))
}

/// Binds a dedicated loopback listener only when the service listens on one
/// specific off-loopback address; that address cannot also be bound here, and
/// a loopback listen address already excludes every remote peer.
///
/// A wildcard address covers loopback itself, so the same port cannot be bound
/// twice and the operator routes are served on the public socket instead. They
/// carry their own credential, which is what protects them either way.
pub(super) async fn bind_operator_listener(listen: SocketAddr) -> Result<Option<TcpListener>> {
    if listen.ip().is_loopback() {
        return Ok(None);
    }
    if listen.ip().is_unspecified() {
        tracing::warn!(
            listen = %listen,
            "a wildcard listen address serves the operator surface on the public socket; it is reachable wherever this binds, behind its credential"
        );
        return Ok(None);
    }
    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), listen.port());
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("cannot listen on {address}"))?;
    tracing::info!(listen = %address, "operator surface bound to its own loopback listener");
    Ok(Some(listener))
}

fn serve_operator(listener: TcpListener, application: axum::Router, shutdown: CancellationToken) {
    let listener = BoundedListener::new(listener, MAX_CONNECTIONS, HEAD_TIMEOUT);
    tokio::spawn(async move {
        if let Err(error) = axum::serve(
            with_peer_info(listener),
            application.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown.cancelled_owned())
        .await
        {
            tracing::error!(%error, "operator listener stopped");
        }
    });
}
