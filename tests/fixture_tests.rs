//! Offline fixture audit: every payload fixture must be valid JSON with the
//! shape the pipeline depends on. No HTTP access, no network.
//!
//! Filter note: `cargo test fixture` runs this file because every test name
//! contains `fixture`.

mod common;

use common::{fixture_json, fixture_names, fixture_text};

#[test]
fn every_fixture_file_parses_as_json() {
    let names = fixture_names();
    assert!(
        !names.is_empty(),
        "tests/fixtures/ has no JSON fixtures; the offline test suite would be vacuous"
    );
    for name in &names {
        let value = fixture_json(name);
        assert!(
            value.is_object(),
            "fixture {name} should be a JSON object, got {value}"
        );
        assert!(
            !fixture_text(name).trim().is_empty(),
            "fixture {name} is empty"
        );
    }
}

#[test]
fn idx_stock_summary_fixture_matches_verified_payload() {
    let document = fixture_json("idx_stock_summary_eod.json");
    assert_eq!(document["recordsTotal"], 945);
    assert_eq!(document["recordsFiltered"], 945);
    let rows = document["data"]
        .as_array()
        .expect("S3 data must be an array");
    assert_eq!(rows.len(), 945);

    // Upstream typo `TradebleShares` (missing `a`) must be preserved verbatim:
    // the ETL renames it, the fixture must not.
    let first = &rows[0];
    assert!(first.get("TradebleShares").is_some());
    assert!(first.get("TradableShares").is_none());

    // Volumes are shares as f64, including odd-lot non-regular trades.
    let non_regular = first["NonRegularVolume"]
        .as_f64()
        .expect("NonRegularVolume must be a JSON float");
    assert!(non_regular > 0.0);

    let bbca = rows
        .iter()
        .find(|row| row["StockCode"] == "BBCA")
        .expect("verified S3 payload contains BBCA");
    assert_eq!(bbca["Close"], 5500.0);
    assert_eq!(bbca["Previous"], 5600.0);
}

#[test]
fn idx_broker_summary_fixture_matches_verified_payload() {
    let document = fixture_json("idx_broker_summary_eod.json");
    assert_eq!(document["recordsTotal"], 88);
    let rows = document["data"]
        .as_array()
        .expect("S4 data must be an array");
    assert_eq!(rows.len(), 88);
    let first = &rows[0];
    assert_eq!(first["IDFirm"], "AD");
    assert_eq!(first["FirmName"], "Sukadana Prima Sekuritas");
    for key in ["No", "IDFirm", "FirmName", "Volume", "Value", "Frequency"] {
        assert!(first.get(key).is_some(), "S4 row is missing {key}");
    }
}

#[test]
fn holiday_fixtures_are_empty_non_trading_envelopes() {
    for name in [
        "idx_broker_summary_holiday.json",
        "idx_stock_summary_holiday.json",
    ] {
        let document = fixture_json(name);
        assert_eq!(document["draw"], 0, "{name} draw");
        assert_eq!(document["recordsTotal"], 0, "{name} recordsTotal");
        assert_eq!(document["recordsFiltered"], 0, "{name} recordsFiltered");
        assert_eq!(
            document["data"].as_array().map(Vec::len),
            Some(0),
            "{name} data must be an empty array"
        );
    }
}

#[test]
fn api_co_id_401_fixture_is_the_verified_envelope() {
    let document = fixture_json("api_co_id_401_response.json");
    assert_eq!(document["is_success"], false);
    let message = document["message"]
        .as_str()
        .expect("verified 401 envelope carries a message");
    assert!(message.contains("API key required in x-api-co-id header"));
}

#[test]
fn api_co_id_orderbook_fixture_is_provisional_but_well_formed() {
    let document = fixture_json("api_co_id_orderbook_response.json");
    assert_eq!(document["is_success"], true);
    let data = &document["data"];
    assert_eq!(data["symbol"], "BBCA");
    assert_eq!(data["as_of"], "2026-11-20T07:42:11Z");
    assert_eq!(data["stale_seconds"], "3");
    assert_eq!(data["volume_unit"], "shares");

    for side in ["bids", "offers"] {
        let levels = data[side]
            .as_array()
            .unwrap_or_else(|| panic!("S1 data.{side} must be an array"));
        assert_eq!(levels.len(), 5, "S1 {side} depth levels");
        for level in levels {
            assert!(
                level["price"].as_f64().is_some(),
                "S1 {side} level price must be an f64"
            );
            assert!(
                level["volume"].as_f64().is_some(),
                "S1 {side} level volume must be an f64"
            );
        }
    }

    // Bids descend from the best bid, offers ascend from the best offer.
    let bids = data["bids"].as_array().unwrap();
    let offers = data["offers"].as_array().unwrap();
    assert!(bids[0]["price"].as_f64().unwrap() < offers[0]["price"].as_f64().unwrap());
    for window in bids.windows(2) {
        assert!(window[0]["price"].as_f64() >= window[1]["price"].as_f64());
    }
    for window in offers.windows(2) {
        assert!(window[0]["price"].as_f64() <= window[1]["price"].as_f64());
    }
}

#[test]
fn api_co_id_broksum_fixture_has_six_broker_rows() {
    let document = fixture_json("api_co_id_broksum_response.json");
    assert_eq!(document["is_success"], true);
    let data = &document["data"];
    assert_eq!(data["symbol"], "BBCA");
    assert_eq!(data["as_of"], "2026-11-20T07:42:11Z");
    assert_eq!(data["volume_unit"], "shares");

    let brokers = data["brokers"]
        .as_array()
        .expect("S2 data.brokers must be an array");
    assert_eq!(brokers.len(), 6);
    for row in brokers {
        for key in [
            "id_firm",
            "firm_name",
            "buy_volume",
            "buy_value",
            "buy_avg_price",
            "sell_volume",
            "sell_value",
            "sell_avg_price",
            "net_volume",
        ] {
            assert!(row.get(key).is_some(), "S2 broker row is missing {key}");
        }
        let buy = row["buy_volume"].as_f64().unwrap();
        let sell = row["sell_volume"].as_f64().unwrap();
        let net = row["net_volume"].as_f64().unwrap();
        assert!(
            (net - (buy - sell)).abs() < 1e-6,
            "net_volume must equal buy_volume - sell_volume"
        );
    }

    // The provisional fixture reuses broker identities from the verified S4 payload.
    let broker_summary = fixture_json("idx_broker_summary_eod.json");
    let known: Vec<&str> = broker_summary["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["IDFirm"].as_str())
        .collect();
    for row in brokers {
        let id_firm = row["id_firm"].as_str().unwrap();
        assert!(
            known.contains(&id_firm),
            "S2 mock broker {id_firm} should exist in the verified S4 payload"
        );
    }
}
