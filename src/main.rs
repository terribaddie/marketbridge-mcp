mod facebook;
mod server;

use std::{net::SocketAddr, sync::Arc};

use anyhow::Context;
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use clap::{Parser, ValueEnum};
use facebook::FacebookClient;
use rmcp::{
    ServiceExt,
    transport::{
        stdio,
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use server::MarketplaceServer;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Transport {
    Stdio,
    Http,
}

#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// MCP transport. Use stdio for Claude Desktop/Code and http for remote clients.
    #[arg(long, value_enum, default_value = "stdio")]
    transport: Transport,

    /// Address used in HTTP mode.
    #[arg(long, env = "MCP_BIND", default_value = "127.0.0.1:8787")]
    bind: SocketAddr,
}

#[derive(Clone)]
struct AuthState {
    api_key: Option<Arc<str>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    init_logging(matches!(args.transport, Transport::Stdio));
    let client = FacebookClient::from_env()?;

    match args.transport {
        Transport::Stdio => {
            tracing::info!("Starting MarketBridge MCP over stdio");
            MarketplaceServer::new(client)
                .serve(stdio())
                .await?
                .waiting()
                .await?;
        }
        Transport::Http => serve_http(args.bind, client).await?,
    }
    Ok(())
}

fn init_logging(stdio_mode: bool) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| "marketbridge_mcp=info".into());
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(!stdio_mode);
    if stdio_mode {
        builder.with_writer(std::io::stderr).init();
    } else {
        builder.init();
    }
}

async fn serve_http(bind: SocketAddr, client: FacebookClient) -> anyhow::Result<()> {
    let cancel = CancellationToken::new();
    let shared = client.clone();
    let service = StreamableHttpService::new(
        move || Ok(MarketplaceServer::new(shared.clone())),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default().with_cancellation_token(cancel.child_token()),
    );

    let auth = AuthState {
        api_key: std::env::var("MCP_API_KEY")
            .ok()
            .filter(|v| !v.is_empty())
            .map(Arc::from),
    };
    if auth.api_key.is_none() {
        tracing::warn!("MCP_API_KEY is not set; the HTTP endpoint is unauthenticated");
    }
    let protected = Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(auth, authorize));
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .merge(protected);
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .context("could not bind HTTP server")?;
    tracing::info!(%bind, "MCP endpoint listening at /mcp");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            cancel.cancel();
        })
        .await?;
    Ok(())
}

async fn authorize(
    State(state): State<AuthState>,
    headers: HeaderMap,
    request: axum::extract::Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let Some(expected) = state.api_key else {
        return Ok(next.run(request).await);
    };
    let supplied = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if supplied == Some(expected.as_ref()) {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}
