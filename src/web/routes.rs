//! Axum router and HTTP handlers for `/api/v1/*` + runtime `ServeDir` SPA.

use std::path::PathBuf;
use std::sync::Arc;

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, Method, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

use crate::config::{AppConfig, Mode};
use crate::web::db::{self, DbError};
use crate::web::dto::*;
use crate::web::queries;

#[derive(Clone)]
pub struct AppState {
    pub cfg: AppConfig,
    pub mode_override: Option<Mode>,
    pub static_dir: PathBuf,
}

fn parse_date_param(raw: Option<&str>) -> Result<Option<i32>, ApiError> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if s.len() != 8 || !s.chars().all(|c| c.is_ascii_digit()) {
        return Err(ApiError::bad_request(format!(
            "invalid date `{s}`: expected 8-digit YYYYMMDD"
        )));
    }
    let dk: i32 = s
        .parse()
        .map_err(|_| ApiError::bad_request(format!("invalid date `{s}`")))?;
    Ok(Some(dk))
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
    retry_after: bool,
}

impl ApiError {
    fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
            retry_after: false,
        }
    }

    fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
            retry_after: false,
        }
    }
}

impl From<DbError> for ApiError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::MissingWarehouse(p) => ApiError {
                status: StatusCode::SERVICE_UNAVAILABLE,
                message: format!(
                    "Warehouse DuckDB belum tersedia di {}. Jalankan `broksum-rs load` atau `broksum-rs seed-demo --out-dir demo_data`.",
                    p.display()
                ),
                retry_after: false,
            },
            DbError::BusyLocked(msg) => ApiError {
                status: StatusCode::SERVICE_UNAVAILABLE,
                message: msg,
                retry_after: true,
            },
            DbError::Other(e) => ApiError {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                message: format!("Internal warehouse query error: {e}"),
                retry_after: false,
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(json!({ "error": self.message }));
        if self.retry_after {
            (
                self.status,
                [(header::RETRY_AFTER, "1")],
                body,
            )
                .into_response()
        } else {
            (self.status, body).into_response()
        }
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let api = Router::new()
        .route("/meta", get(get_meta))
        .route("/dates", get(get_dates))
        .route("/watchlist/anomalies", get(get_watchlist_anomalies))
        .route("/stocks/{code}/overview", get(get_stock_overview))
        .route("/stocks/{code}/orderbook", get(get_stock_orderbook))
        .route("/stocks/{code}/brokers", get(get_stock_brokers))
        .route("/stocks/{code}/history", get(get_stock_history))
        .route("/market/stocks", get(get_market_stocks))
        .route("/market/brokers", get(get_market_brokers))
        .route("/health/warehouse", get(get_health_warehouse))
        .fallback(api_not_found);

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::OPTIONS])
        .allow_headers(Any);

    let static_dir = state.static_dir.clone();
    let index_path = static_dir.join("index.html");

    let router = Router::new()
        .nest("/api/v1", api)
        .layer(cors)
        .with_state(state);

    if index_path.is_file() {
        let serve_dir = ServeDir::new(&static_dir).fallback(ServeFile::new(index_path));
        router.fallback_service(serve_dir)
    } else {
        router.fallback(get(missing_static_ui))
    }
}

async fn api_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "endpoint /api/v1 tidak ditemukan" })),
    )
        .into_response()
}

async fn missing_static_ui() -> Html<&'static str> {
    Html(
        "<!doctype html><html><body style='font-family:system-ui,sans-serif;padding:2rem;background:#F7F8F8;color:#141A1A'>\
         <h2>broksum-rs Web API aktif</h2>\
         <p>Static SPA belum dibangun di <code>./web/dist</code>. Jalankan:</p>\
         <pre>cd web &amp;&amp; npm install &amp;&amp; npm run build</pre>\
         <p>Atau untuk development Vite: <code>cd web &amp;&amp; npm run dev</code>.</p>\
         </body></html>",
    )
}

async fn get_meta(State(state): State<Arc<AppState>>) -> Result<Json<MetaResponse>, ApiError> {
    let mode = queries::resolve_effective_mode(&state.cfg, state.mode_override);
    let db_path = state.cfg.db_path.clone();
    if !db_path.is_file() {
        return Ok(Json(MetaResponse {
            mode: mode.as_str().to_string(),
            warehouse_ready: false,
            latest_trading_date: None,
            latest_trading_full_date: None,
            watchlist: state.cfg.watchlist.clone(),
            freshness: FreshnessInfo {
                date_key: None,
                last_captured_wib: None,
                slots_present: 0,
                slots_total: if mode == Mode::Fallback3a { 2 } else { 5 },
                source: "missing".to_string(),
            },
        }));
    }
    let cfg = state.cfg.clone();
    let res = db::query_readonly(db_path, move |conn| queries::query_meta(conn, &cfg, mode)).await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct DatesParams {
    limit: Option<usize>,
}

async fn get_dates(
    State(state): State<Arc<AppState>>,
    Query(q): Query<DatesParams>,
) -> Result<Json<DatesResponse>, ApiError> {
    let db_path = state.cfg.db_path.clone();
    if !db_path.is_file() {
        return Ok(Json(DatesResponse { dates: Vec::new() }));
    }
    let cfg = state.cfg.clone();
    let limit = q.limit.unwrap_or(60);
    let res = db::query_readonly(db_path, move |conn| queries::query_dates(conn, &cfg, limit)).await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct DateOnlyParams {
    date: Option<String>,
}

async fn get_watchlist_anomalies(
    State(state): State<Arc<AppState>>,
    Query(q): Query<DateOnlyParams>,
) -> Result<Json<WatchlistAnomaliesResponse>, ApiError> {
    let mode = queries::resolve_effective_mode(&state.cfg, state.mode_override);
    let explicit_date = parse_date_param(q.date.as_deref())?;
    if !state.cfg.db_path.is_file() {
        return Ok(Json(WatchlistAnomaliesResponse::Unverified {
            date_key: explicit_date,
            is_trading_day: false,
            rows: Vec::new(),
            notice: "Database warehouse belum diinisialisasi. Jalankan `broksum-rs load` atau `broksum-rs seed-demo --out-dir demo_data`.".to_string(),
        }));
    }
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_watchlist_anomalies(conn, mode, explicit_date)
    })
    .await?;
    Ok(Json(res))
}

async fn get_stock_overview(
    State(state): State<Arc<AppState>>,
    AxumPath(code): AxumPath<String>,
    Query(q): Query<DateOnlyParams>,
) -> Result<Json<StockOverviewResponse>, ApiError> {
    let mode = queries::resolve_effective_mode(&state.cfg, state.mode_override);
    let explicit_date = parse_date_param(q.date.as_deref())?;
    let code_for_err = code.clone();
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_stock_overview(conn, mode, &code, explicit_date)
    })
    .await?;
    match res {
        Some(overview) => Ok(Json(overview)),
        None => Err(ApiError::not_found(format!(
            "Saham `{}` tidak ditemukan di Dim_Stock",
            code_for_err.trim().to_ascii_uppercase()
        ))),
    }
}

#[derive(Deserialize)]
struct OrderbookParams {
    date: Option<String>,
    slot: Option<String>,
    levels: Option<usize>,
}

async fn get_stock_orderbook(
    State(state): State<Arc<AppState>>,
    AxumPath(code): AxumPath<String>,
    Query(q): Query<OrderbookParams>,
) -> Result<Json<StockOrderbookResponse>, ApiError> {
    let explicit_date = parse_date_param(q.date.as_deref())?;
    let slot = q.slot.unwrap_or_else(|| "PRE_CLOSE".to_string());
    let levels = q.levels.unwrap_or(48);
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_stock_orderbook(conn, &code, explicit_date, &slot, levels)
    })
    .await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct BrokersParams {
    date: Option<String>,
    top: Option<usize>,
    sort: Option<String>,
}

async fn get_stock_brokers(
    State(state): State<Arc<AppState>>,
    AxumPath(code): AxumPath<String>,
    Query(q): Query<BrokersParams>,
) -> Result<Json<StockBrokersResponse>, ApiError> {
    let explicit_date = parse_date_param(q.date.as_deref())?;
    let top = q.top.unwrap_or(10);
    let sort = q.sort.unwrap_or_else(|| "net_lot".to_string());
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_stock_brokers(conn, &code, explicit_date, top, &sort)
    })
    .await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct HistoryParams {
    end_date: Option<String>,
    days: Option<usize>,
}

async fn get_stock_history(
    State(state): State<Arc<AppState>>,
    AxumPath(code): AxumPath<String>,
    Query(q): Query<HistoryParams>,
) -> Result<Json<StockHistoryResponse>, ApiError> {
    let mode = queries::resolve_effective_mode(&state.cfg, state.mode_override);
    let end_date = parse_date_param(q.end_date.as_deref())?;
    let days = q.days.unwrap_or(10);
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_stock_history(conn, mode, &code, end_date, days)
    })
    .await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct MarketStocksParams {
    date: Option<String>,
    q: Option<String>,
    filter: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<usize>,
    page_size: Option<usize>,
}

async fn get_market_stocks(
    State(state): State<Arc<AppState>>,
    Query(params): Query<MarketStocksParams>,
) -> Result<Json<MarketStocksResponse>, ApiError> {
    let explicit_date = parse_date_param(params.date.as_deref())?;
    let filter = params.filter.unwrap_or_else(|| "all".to_string());
    let sort = params.sort.unwrap_or_else(|| "net_foreign".to_string());
    let dir = params.dir.unwrap_or_else(|| "desc".to_string());
    let page = params.page.unwrap_or(1);
    let page_size = params.page_size.unwrap_or(50);
    let q_str = params.q;
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_market_stocks(
            conn,
            explicit_date,
            q_str.as_deref(),
            &filter,
            &sort,
            &dir,
            page,
            page_size,
        )
    })
    .await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct MarketBrokersParams {
    date: Option<String>,
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
}

async fn get_market_brokers(
    State(state): State<Arc<AppState>>,
    Query(params): Query<MarketBrokersParams>,
) -> Result<Json<MarketBrokersResponse>, ApiError> {
    let explicit_date = parse_date_param(params.date.as_deref())?;
    let sort = params.sort.unwrap_or_else(|| "value".to_string());
    let dir = params.dir.unwrap_or_else(|| "desc".to_string());
    let q_str = params.q;
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_market_brokers(conn, explicit_date, q_str.as_deref(), &sort, &dir)
    })
    .await?;
    Ok(Json(res))
}

#[derive(Deserialize)]
struct HealthParams {
    days: Option<usize>,
}

async fn get_health_warehouse(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HealthParams>,
) -> Result<Json<HealthWarehouseResponse>, ApiError> {
    let mode = queries::resolve_effective_mode(&state.cfg, state.mode_override);
    if !state.cfg.db_path.is_file() {
        let (pipeline, quota) = queries::read_pipeline_and_quota(&state.cfg, mode);
        return Ok(Json(HealthWarehouseResponse {
            warehouse_ready: false,
            db_path: state.cfg.db_path.to_string_lossy().into_owned(),
            db_size_bytes: 0,
            pipeline,
            quota,
            table_counts: Vec::new(),
            slot_matrix: Vec::new(),
        }));
    }
    let cfg = state.cfg.clone();
    let days = params.days.unwrap_or(14);
    let res = db::query_readonly(state.cfg.db_path.clone(), move |conn| {
        queries::query_health_warehouse(conn, &cfg, mode, days)
    })
    .await?;
    Ok(Json(res))
}
