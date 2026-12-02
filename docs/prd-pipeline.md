# PRD: Pipeline Data Warehouse IDX (`broksum-rs`)

**Status:** Terimplementasi (`hybrid_3b` aktif; lapisan Web Dashboard terpisah di [`architecture.md`](architecture.md) & [`design.md`](design.md)).  
**Pendekatan:** Hybrid Multi-Source **Opsi 3B** (`api.co.id` + IDX Publik) dengan degradasi otomatis **Opsi 3A** (Pure IDX).

---

## 1. Tujuan & Batasan

- **Tujuan:** Otomasi *capture → staging → normalisasi → Star Schema DuckDB* untuk menganalisis kontras **Niat (Orderbook Intraday S1)** vs **Realisasi (Broksum EOD S2 & Foreign Flow S3)** dengan prinsip DW (*Integrated, Time-Variant, Non-Volatile, Subject-Oriented*).
- **In-Scope:** Preflight 2-hit, penjadwalan 5 slot/hari, proteksi rate-limit/Cloudflare/hari libur, ETL pure-SQL idempoten, klasifikasi anomali 3B/3A.
- **Out-of-Scope:** Eksekusi trading otomatis, bypass auth/CAPTCHA, scraping platform ber-login (Stockbit/IPOT/RTI/Ajaib) atau ToS terlarang (TradingView), serta `IDX GetTradingInfoDaily` (`BestBid/Offer = 0` saat tutup).

---

## 2. Sumber Data & Gerbang Preflight

| ID | Sumber & Endpoint | Granularitas | Auth & Batasan | Peran DW |
|---|---|---|---|---|
| **S1** | `api.co.id` `GET /idx/v2/orderbook/{symbol}` | Multi-level/emiten (48 level) | `x-api-co-id` / Bearer; Free 500 hit/bln, 30 req/mnt | `Fact_OrderbookSnapshot` |
| **S2** | `api.co.id` `GET /idx/v2/broker-summary/{symbol}` | Broker/emiten (EOD) | Sama dengan S1 | `Fact_StockBrokerSummary` |
| **S3** | IDX `GET /primary/TradingSummary/GetStockSummary?date=YYYYMMDD` | 1-level + Foreign + NonReg (945 emiten, EOD, ±628 KB) | Tanpa auth; Cloudflare; cache 300s | `Fact_StockDailySummary` + `Dim_Stock` |
| **S4** | IDX `GET /primary/TradingSummary/GetBrokerSummary?length=9999&start=0&date=YYYYMMDD` | Market-wide (~88 broker, EOD; `code=` diabaikan) | Sama dengan S3 | `Fact_MarketBrokerSummary` + `Dim_Broker` |

**Preflight Gate (maks 2 hit: 1× S1 + 1× S2):**
- `200` + JSON valid → kunci `hybrid_3b` di `warehouse/pipeline_state.json`.
- `401`/`403` → aktifkan `fallback_3a` (slot S1/S2 di-skip dengan 0 request; hanya S3+S4).
- `5xx`/timeout → exit non-zero tanpa mengubah mode.

---

## 3. Aturan Operasional, Kuota & ETL

### Kuota & Jadwal (Senin–Jumat, `Asia/Jakarta` / WIB)
- **Budget default:** 15 emiten watchlist × 4 hit/hari (3× S1 + 1× S2) = **60 hit/hari** → **300 hit / 5 hari bursa** (cap operasional `450` vs batas Free `500` di `warehouse/quota_state.json`).
- **5 Slot:** `08:55` (`pre-open`, S1) · `12:00` (`mid-day`, S1) · `15:55` (`pre-close`, S1) · `16:30` (`eod-broksum`, S2) · `21:55` (`eod-idx`, S3+S4).

### Proteksi HTTP
- **IDX (S3/S4):** Plain-first → ambil cookie `__cf_bm` + retry 1× hanya saat `403`. Jangan poll <300s. `recordsTotal: 0` → catat non-trading day & exit 0 tanpa retry. `302` → fail jelas.
- **`api.co.id` (S1/S2):** Delay ≥2–3s antar request (`request_delay_ms = 2500`), exponential backoff terbatas pada `429`/`5xx`, hard-stop pada `401`.

### Normalisasi ETL (Staging → DuckDB)
1. **Ticker:** Hapus sufiks/prefiks (`BBCA.JK`, `IDX:BBCA` → `BBCA`, uppercase).
2. **Waktu:** Konversi UTC (`as_of` berakhiran `Z`) → WIB (UTC+7).
3. **Satuan Volume:** Konversi lembar → **Lot (`÷ 100.0`, `DOUBLE`)** agar odd-lot `NonRegularVolume` presisi.
4. **Typo hulu IDX:** `TradebleShares` (S3) → `TradableShares` (`Dim_Stock`).
5. **Auto-master `Dim_Broker`:** Upsert `(IDFirm, FirmName)` dari S4 (tanpa tabel statis manual).
6. **Non-Volatile & Idempoten:** Snapshot baru tidak menimpa slot lain; upsert via composite key mencegah duplikasi saat `load` diulang.

---

## 4. Logic Analitik & Klasifikasi Anomali

- **Bid/Offer Ratio (Top-5 Level S1):** `SUM(BidVolumeLot) / SUM(OfferVolumeLot)` → Bid dominan `≥ 2.0`, Offer dominan `≤ 0.5`. Bila `Offer = 0` & `Bid > 0` → sentinel SQL `999999.0`.
- **Broksum (S2) & Foreign (S3):** Bandingkan Top-3 Net Buy vs Top-3 Net Sell (S2) dan `NetForeignFlow = ForeignBuyLot - ForeignSellLot` (S3).
- **5 Label Harian (`vw_daily_anomaly_3b`):**
  - `VALID_ACCUMULATION`: Bid dominan ≥2/3 slot **dan** Top-3 Net Buy dominan (+ harga tutup menguat/stabil).
  - `POTENTIAL_FAKE_BID`: Bid dominan intraday, **tetapi** distribusi Top-3 atau harga tutup melemah.
  - `POTENTIAL_FAKE_OFFER`: Offer dominan intraday, **tetapi** Top-3 akumulasi kuat.
  - `INCOMPLETE_DATA`: Salah satu slot S1/S2 belum lengkap (tetap disimpan, tidak dibuang).
  - `NEUTRAL`: Data lengkap tanpa anomali melewati ambang batas.
- **Mode 3A (`vw_daily_market_3a`):** Korelasi tekanan Best Bid/Offer + Foreign Flow (S3) dengan konteks broker pasar (S4), tanpa label anomali sintetis.

---

## 5. Star Schema (`sql/00_schema.sql`)

- **5 Dimensi:**
  - `Dim_Date` (`DateKey YYYYMMDD`, `FullDate`, `DayOfWeek`, `IsTradingDay`, `Month`, `Quarter`, `Year`)
  - `Dim_TimeSlot` (`TimeSlotKey`, `SlotName` ∈ `PRE_OPEN|MID_DAY|PRE_CLOSE|EOD`, `ScheduledTimeWIB`)
  - `Dim_Stock` (`StockKey`, `StockCode`, `ListedShares`, `TradableShares`, `IsWatchlist`)
  - `Dim_Broker` (`BrokerKey`, `IDFirm`, `FirmName`)
  - `Dim_Source` (`SourceKey`, `SourceName`, `EndpointName`)
- **4 Fakta:**
  - `Fact_OrderbookSnapshot` *(Date × TimeSlot × Stock × PriceLevel — S1)*: `PriceLevel`, `BidPrice`, `BidVolumeLot`, `OfferPrice`, `OfferVolumeLot`, `CapturedAtWIB`
  - `Fact_StockBrokerSummary` *(Date × Stock × Broker — S2)*: `BuyVolumeLot`, `BuyValue`, `BuyAvgPrice`, `SellVolumeLot`, `SellValue`, `SellAvgPrice`, `NetVolumeLot`
  - `Fact_StockDailySummary` *(Date × Stock — S3)*: `ClosePrice`, `BestBid`, `BestBidVolumeLot`, `BestOffer`, `BestOfferVolumeLot`, `ForeignBuyLot`, `ForeignSellLot`, `NonRegularVolumeLot`
  - `Fact_MarketBrokerSummary` *(Date × Broker — S4)*: `TotalVolumeLot`, `TotalValue`, `TotalFrequency`

---

## 6. Guardrails Dev & Acceptance

- Pisahkan `DEV_API_KEY` dan `PROD_API_KEY` lewat env (0 secret hardcoded).
- **Capture Once, Mock Locally:** Semua unit/integration test memakai `wiremock` + `tests/fixtures/` tanpa live HTTP.
- **Acceptance:** Preflight tercatat (3B/3A), 5 slot jalan tanpa error & exit 0 saat libur, ETL Staging → 9 tabel Star Schema idempoten, dan view analitik menghasilkan klasifikasi 3B/3A valid.
