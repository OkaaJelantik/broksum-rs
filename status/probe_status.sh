#!/usr/bin/env bash
# Uji status katalog: probe ulang semua sumber, simpan bukti ke status/<RUN>/
# Pakai: bash status/probe_status.sh [YYYY-MM-DD]
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
RUN="status/${1:-$(date +%F)}"
UA="Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
J="/tmp/jar_$(date +%s)"; : > "$J"
mkdir -p "$RUN"
st(){ # st <slug> <url> [GET|POST] [data] [follow=L|N]
  slug=$1; u=$2; m=${3:-GET}; data=${4:-}; fol=${5:-L}
  d="$RUN/$slug"; mkdir -p "$d"
  if [ "$m" = "POST" ]; then
    curl -sS -D "$d/response.headers" -o "$d/response.body" -w '%{http_code}|%{time_total}|%{content_type}' \
      --max-time 40 -A "$UA" -b "$J" -c "$J" -H "Content-Type: application/json" --data "$data" "$u" > "$d/.meta" 2>"$d/.err"
  elif [ "$fol" = "L" ]; then
    curl -sS -D "$d/response.headers" -o "$d/response.body" -w '%{http_code}|%{time_total}|%{content_type}' \
      --max-time 40 -A "$UA" -b "$J" -c "$J" -L "$u" > "$d/.meta" 2>"$d/.err"
  else
    curl -sS -D "$d/response.headers" -o "$d/response.body" -w '%{http_code}|%{time_total}|%{content_type}' \
      --max-time 40 -A "$UA" -b "$J" -c "$J" "$u" > "$d/.meta" 2>"$d/.err"
  fi
  IFS='|' read -r code t ctype < "$d/.meta"
  err=$(tr -d '\n' < "$d/.err")
  { echo "# captured $(date -Iseconds)  run=$RUN"; echo "$m $u"
    [ -n "$data" ] && echo "Body: $data"
    echo "User-Agent: $UA"; echo "Auth: none"; echo "---"
    echo "response: HTTP $code, bytes=$(stat -c%s "$d/response.body" 2>/dev/null || echo 0), ${t}s, $ctype"
    [ -n "$err" ] && echo "curl-err: $err"; } > "$d/request.txt"
  rm -f "$d/.meta" "$d/.err"
  printf "%-34s HTTP %-4s %8s B  %ss\n" "$slug" "$code" "$(stat -c%s "$d/response.body" 2>/dev/null || echo 0)" "$t"
  sleep 1.5
}
D=${2:-20261120}   # tanggal sesi terakhir bursa (YYYYMMDD)
echo "== IDX dingin (tanpa cookie) =="; st idx-broksum-cold "https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary?length=5&start=0&date=$D"
echo "== IDX JSON =="
st idx-broksum-sesi "https://www.idx.co.id/primary/TradingSummary/GetBrokerSummary?length=9999&start=0&date=$D"
st idx-stocksummary-sesi "https://www.idx.co.id/primary/TradingSummary/GetStockSummary?date=$D"
st idx-tradinginfodaily-bbca "https://www.idx.co.id/primary/ListedCompany/GetTradingInfoDaily?code=BBCA"
st idx-robots "https://www.idx.co.id/robots.txt"
st idx-id-broksum-html "https://idx.id/en/market-data/trading-summary/broker-summary"
echo "== ber-key / ber-login =="
st api-co-id-orderbook "https://use.api.co.id/idx/v2/orderbook/BBCA"
st stockbit-exodus "https://exodus.stockbit.com/marketdetectors/BBCA"
st stockbit-orderbook "https://stockbit.com/symbol/BBCA/orderbook"
st ipot-broksum-301 "https://www.indopremier.com/ipotnews/brokerSummary.php?code=BMRI" GET "" N
echo "== broker & portal =="
st rti-market "https://www.rti.co.id/?m_id=10"
st rti-robots "https://www.rti.co.id/robots.txt"
st ajaib-home "https://ajaib.co.id/"
echo "== agregator =="
st tradingview-scanner "https://scanner.tradingview.com/indonesia/scan" POST '{"symbols":{"tickers":["IDX:BBCA","IDX:BBRI"]},"columns":["name","close","bid","ask","volume","change"]}'
st bandarmetrics-market "https://bandarmetrics.com/market-overview"
st pasardana-stock "https://pasardana.id/stock/BBCA"
