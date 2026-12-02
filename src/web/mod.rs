//! Read-only local HTTP server (`broksum-rs serve`) for the Web Dashboard.

pub mod db;
pub mod dto;
pub mod queries;
pub mod routes;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};

use crate::config::{AppConfig, Mode};
use routes::AppState;

/// Configuration for `broksum-rs serve`.
#[derive(Clone, Debug)]
pub struct ServeConfig {
    pub host: String,
    pub port: u16,
    pub mode_override: Option<Mode>,
    pub static_dir: PathBuf,
}

/// Start the Axum HTTP server serving `/api/v1/*` and `--static-dir`.
pub async fn serve(cfg: AppConfig, serve_cfg: ServeConfig) -> Result<()> {
    // Initialize views once if an older DB lacks them before entering RO mode.
    db::ensure_views_if_missing(&cfg.db_path)?;

    let addr: SocketAddr = format!("{}:{}", serve_cfg.host, serve_cfg.port)
        .parse()
        .with_context(|| format!("invalid bind address {}:{}", serve_cfg.host, serve_cfg.port))?;

    let state = Arc::new(AppState {
        cfg,
        mode_override: serve_cfg.mode_override,
        static_dir: serve_cfg.static_dir,
    });
    let app = routes::build_router(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("cannot bind HTTP server to {addr}"))?;

    tracing::info!(%addr, "broksum-rs web dashboard listening");
    println!("broksum-rs serve listening on http://{addr}");

    axum::serve(listener, app)
        .await
        .context("HTTP server terminated with error")
}
