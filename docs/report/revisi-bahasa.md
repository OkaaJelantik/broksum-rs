Ringkasan revisi bahasa
Laporan: broksum-rs
Tanggal: 2026-12-02
Dasar permintaan: pengguna meminta istilah Indonesia yang dipaksakan dikembalikan ke istilah teknis aslinya (channel, broker summary, tools) dan menyertakan catatan revisi untuk evaluasi skills/preset agent.

Keputusan umum
Kebijakan bahasa laporan diubah dari campuran indonesia-baku ke indonesia-teknis: prosa tetap Bahasa Indonesia, tetapi istilah teknis, nama berkas, nama kolom, nama subcommand, dan istilah domain pasar memakai bentuk aslinya. Istilah yang diganti adalah yang tidak punya padanan Indonesia yang lazim dipakai praktisi, bukan seluruh kata serapan.

Padanan istilah yang diganti
kanal menjadi channel
perkakas baris perintah menjadi command-line tool
ringkasan broker menjadi broker summary
ringkasan harian menjadi daily summary
ringkasan perdagangan per saham menjadi stock summary
buku order menjadi orderbook
potret menjadi snapshot
potret buku order menjadi orderbook snapshot
kedalaman bid dan ask menjadi bid/ask depth
tingkat harga menjadi price level
tingkat pasar menjadi tingkat market
kode broker menjadi broker code
gudang data menjadi data warehouse
skema bintang menjadi star schema
tabel dimensi menjadi dimension table
tabel fakta menjadi fact table
skrip menjadi script
berkas menjadi file
berkas mentah menjadi raw file
pemuatan menjadi load
pengambilan dan pengambilan data menjadi capture
penyajian menjadi analyze
penjadwal menjadi penjadwal atau scheduler mengikuti konteks kalimat
pemantauan dan daftar pemantauan menjadi watchlist
kuota berbayar dan permintaan berbayar menjadi paid request
pagu internal menjadi internal cap
jeda antarpemintaan menjadi request delay
percobaan ulang menjadi retry
percobaan menjadi attempt
kegagalan sebagian menjadi partial failure
berhenti keras menjadi hard stop
penulisan atomik menjadi atomic write
hari bursa libur dan hari tanpa perdagangan menjadi non-trading day
daftar data menjadi array data
jawaban menjadi respons
galat jaringan menjadi network error
kode galat menjadi error code
waktu tunggu habis menjadi timeout
kode keluar menjadi exit code
berkas lingkungan menjadi env file
penanaman skrip menjadi embed
dibangun ulang menjadi di-rebuild
mengabaikan kunci yang sudah ada menjadi mengabaikan key yang sudah ada
luring menjadi offline
uji satuan menjadi unit test
uji integrasi menjadi integration test
contoh data uji menjadi fixture
pustaka pihak ketiga menjadi dependency
mesin basis data tertanam menjadi embedded database engine
pembungkus menjadi wrapper
kompilasi menjadi build
kompilasi ulang penuh menjadi full rebuild
kompilasi paralel menjadi build paralel
pembacaan argumen menjadi argument parsing
pemrosesan waktu menjadi datetime
penanganan galat menjadi error handling
penyimpanan berkas menjadi filesystem
keadaan menjadi state
jejak audit menjadi audit trail
ruas menjadi field
nilai kosong menjadi NULL
rasio menjadi ratio
normalisasi zona waktu menjadi timezone
arus dana asing menjadi foreign flow
transaksi per broker menjadi agregat transaksi per broker

Perubahan struktur dan judul
Subbab Verifikasi Kredensial dan Pemilihan Mode menjadi Preflight Kredensial dan Pemilihan Mode
Subbab Penjadwalan, Kuota, dan Etika Permintaan menjadi Penjadwalan, Kuota, dan Batas Permintaan
Subbab Konteks Direktori dan Tanggung Jawab Modul menjadi Struktur Direktori dan Tanggung Jawab Modul
Subbab Model Data Gudang menjadi Model Data Warehouse
Subbab Mekanisme Ketahanan dan Idempotensi menjadi Ketahanan dan Idempotensi
Judul Tabel 2.2 Keputusan mode berdasarkan hasil verifikasi menjadi Keputusan mode berdasarkan hasil preflight
Judul Tabel 2.3 Slot pengambilan dan waktunya menjadi Slot capture dan waktunya
Judul Tabel 2.5 Tabel pada gudang data menjadi Tabel pada data warehouse
Judul Tabel 2.6 Jumlah baris hasil pemuatan satu tanggal uji menjadi Jumlah baris hasil load satu tanggal uji
Kalimat pembuka daftar tujuan diubah dari Adapun tujuan dari pelaksanaan proyek ini adalah sebagai berikut menjadi Tujuan dari proyek ini adalah sebagai berikut

Perubahan isi tabel
Tabel 2.1 kolom Isi dan Peran sekarang memakai istilah depth, snapshot, broker code, dan daily summary; slot ditulis sebagai nama berkas dan subcommand, yaitu pre_open, mid_day, pre_close, eod_broksum, eod_idx
Tabel 2.2 kolom Hasil probe memakai istilah network error dan timeout, kolom Perilaku memakai exit code dan error message
Tabel 2.3 kolom Keterangan memakai orderbook snapshot, broker summary, dan stock summary
Tabel 2.4 seluruh sel memakai istilah teknis: path, config file, watchlist, HTTP client, file cache, cookie anti-bot, hard stop, raw file, manifest, cache freshness, temporary view, embedded ETL, row count, analytical view, schema, embed, runtime
Tabel 2.5 kolom Jenis menjadi dimension dan fact, bukan tabel dimensi dan tabel fakta
Tabel 2.6 tidak berubah isinya, hanya judulnya

Perubahan pada blok kode
Pohon direktori: baris config/ menjadi config template + env file template, baris deploy/systemd/ menjadi service unit + lima timer, baris sql/ menjadi 00 schema dan analytical view, baris tests/ menjadi integration test offline, baris staging/ menjadi raw file per tanggal

Yang sengaja tidak diubah
Nama subcommand, nama berkas, nama kolom, dan nama tabel tetap apa adanya, termasuk preflight, capture, load, analyze, hybrid_3b, fallback_3a, pipeline_state.json, quota_state.json, _manifest.jsonl, dan seluruh nama Dim_ serta Fact_
Angka dan satuan tetap seperti aslinya, termasuk 2.500 milidetik, tiga ratus detik, lima ratus per bulan, empat ratus lima puluh, dan 2,2711
Istilah pasar yang lazim dalam Bahasa Indonesia dipertahankan, yaitu emiten, saham, bursa, sesi, pembukaan, penutupan, beli, jual, lot, dan harga
Prosa penghubung tetap Bahasa Indonesia, sehingga laporan tidak berubah menjadi tulisan berbahasa Inggris

Catatan untuk evaluasi skills dan preset
Masalah yang muncul: preset penulisan memaksa kebijakan indonesia-baku yang menerjemahkan seluruh istilah teknis, padahal pengguna laporan proyek perangkat lunak justru membaca istilah aslinya. Kebijakan ini sebaiknya dipilih per laporan, bukan diseragamkan.
Titik perbaikan yang disarankan ada di skill laporan-profil, pada bagian penentuan kebijakan bahasa: tawarkan tiga pilihan, yaitu indonesia-baku, indonesia-teknis, dan teknis-penuh, lalu simpan pilihannya di profil-laporan.md agar konsisten antar bab.
Daftar padanan istilah di atas sebaiknya menjadi lampiran tetap, misalnya glosarium-teknis.md di skill, sehingga revisi berikutnya tidak perlu memindai dokumen dari awal.
Pemeriksaan otomatis yang layak ditambahkan ke skrip format: pindai dokumen terhadap daftar istilah terlarang, misalnya kanal, perkakas, berkas, pemuatan, pengambilan, gudang data, dan laporkan kemunculannya beserta nomor subbab.

Penanda miring untuk istilah teknis
Istilah teknis yang tidak ada di KBBI dimiringkan otomatis oleh build.py, bukan diketik manual, supaya konsisten dan mudah diubah. Daftar istilahnya ada di istilah.json dan diproses oleh build.py menjadi ekspresi pencarian; setiap istilah dimiringkan hanya pada kemunculan pertamanya.
Cakupan aturan: berlaku pada paragraf isi, butir daftar, sel tabel, dan caption tabel serta gambar. Tidak berlaku pada judul subbab dan blok kode, karena keduanya sudah dibedakan oleh gayanya sendiri.
Istilah yang dimiringkan antara lain channel, command-line tool, daily summary, stock summary, broker summary, orderbook snapshot, orderbook, snapshot, intraday, bid, ask, bid/ask, depth, price level, foreign flow, trading day, non-trading day, capture, load, preflight, analyze, subcommand, endpoint, payload, slot, cache, timer, watchlist, manifest, staging, warehouse, data warehouse, star schema, dimension table, fact table, temporary view, analytical view, raw file, state file, atomic write, audit trail, paid request, internal cap, request delay, hard stop, partial failure, network error, error code, exit code, row count, date key, ETL, probe, retry, attempt, fallback, hybrid, pipeline, build, rebuild, full rebuild, fixture, wrapper, runtime, offline, binary, crate, tool, daemon, ratio, NULL, embed, embedded, argument parsing, error handling.
Istilah yang sengaja tidak dimiringkan karena sudah masuk KBBI dan lazim dipakai: file, data, sistem, proses, modul, tabel, struktur, server, mode, format, view, schema, header, payload bila dipakai sebagai kata umum, serta seluruh istilah pasar berbahasa Indonesia seperti emiten, saham, sesi, lot, harga, beli, dan jual.
Nama berkas, nama subcommand, nama kolom, nama tabel, dan nilai literal seperti preflight, capture, load, analyze, hybrid_3b, fallback_3a, INCOMPLETE_DATA, pipeline_state.json, dan _manifest.jsonl tetap memakai gaya kode, bukan miring, agar tidak tertukar dengan istilah umum pada prosa.
Cara mengubah: tambah atau hapus entri di istilah.json, lalu jalankan ulang build.py. Tidak perlu menyunting isi.json.
