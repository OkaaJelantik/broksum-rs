//! Parameterized read-only DuckDB queries and local state readers for `/api/v1/*`.

mod common;
mod health;
mod market;
mod meta;
mod stock;
mod watchlist;

pub use common::{resolve_effective_mode, resolve_target_date};
pub use health::{query_health_warehouse, read_pipeline_and_quota};
pub use market::{query_market_brokers, query_market_stocks};
pub use meta::{query_dates, query_meta};
pub use stock::{
    query_stock_brokers, query_stock_history, query_stock_orderbook, query_stock_overview,
};
pub use watchlist::query_watchlist_anomalies;
