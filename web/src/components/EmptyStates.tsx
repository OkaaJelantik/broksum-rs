export function EmptyWarehouseState() {
  return (
    <div className="max-w-2xl mx-auto my-12 p-6 panel-surface">
      <div
        className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-xs font-semibold mb-3"
        style={{
          backgroundColor: 'var(--incomplete-bg)',
          border: '1px solid var(--incomplete-border)',
          color: 'var(--incomplete-ink)',
        }}
      >
        — Database Belum Terisi
      </div>
      <h1 className="text-xl font-bold mb-2" style={{ color: 'var(--text-primary)' }}>
        Warehouse DuckDB belum diinisialisasi
      </h1>
      <p className="text-sm leading-relaxed mb-4" style={{ color: 'var(--text-secondary)' }}>
        File <code className="font-mono-code">idx_dw.duckdb</code> belum ditemukan atau belum memuat fakta transaksi.
        Jalankan salah satu perintah berikut di terminal untuk memuat data lokal (nol panggilan web eksternal):
      </p>
      <div
        className="p-3 rounded-[6px] font-mono-code text-xs space-y-1.5"
        style={{
          backgroundColor: 'var(--bg-subtle)',
          border: '1px solid var(--border-subtle)',
          color: 'var(--text-primary)',
        }}
      >
        <div># Muat data staging existing:</div>
        <div>broksum-rs load --date 20261201</div>
        <div className="pt-1"># Atau buat demo bundle terisolasi (0 kuota API):</div>
        <div>broksum-rs seed-demo --out-dir demo_data</div>
      </div>
    </div>
  );
}

export function HolidayEmptyState({ dateLabel }: { dateLabel: string }) {
  return (
    <div className="max-w-2xl mx-auto my-8 p-6 panel-surface">
      <div
        className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-xs font-semibold mb-3"
        style={{
          backgroundColor: 'var(--incomplete-bg)',
          border: '1px solid var(--incomplete-border)',
          color: 'var(--incomplete-ink)',
        }}
      >
        — Hari Libur / Non-Bursa
      </div>
      <h2 className="text-lg font-bold mb-1.5" style={{ color: 'var(--text-primary)' }}>
        Tidak ada sesi perdagangan pada {dateLabel}
      </h2>
      <p className="text-sm leading-relaxed" style={{ color: 'var(--text-secondary)' }}>
        Bursa Efek Indonesia tutup pada tanggal ini (<code className="font-mono-code">IsTradingDay = false</code>).
        Pilih tanggal hari bursa lain pada pemilih tanggal di bilah atas untuk meninjau analitik.
      </p>
    </div>
  );
}

export function UnverifiedBanner({ notice }: { notice: string }) {
  return (
    <div
      className="p-4 rounded-[8px] mb-4 text-sm"
      style={{
        backgroundColor: 'var(--fake-offer-bg)',
        border: '1px solid var(--fake-offer-border)',
        color: 'var(--fake-offer-ink)',
      }}
    >
      <span className="font-semibold">△ Pipeline Belum Diverifikasi:</span> {notice}
    </div>
  );
}
