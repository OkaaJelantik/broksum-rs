# Bukti render: Stockbit orderbook → login wall

Capture: 2026-11-18 ~20:57 WITA, Lightpanda (headless).

URL: `https://stockbit.com/symbol/BBCA/orderbook`

Body HTML mentah (`response.body`, 48.328 byte) hanya shell SPA — tidak memuat teks
login. Karena itu isi final diverifikasi lewat render browser. Hasil render
(`markdown`, maxBytes 2500):

```
3 iframe(s) were not loaded: subframe loading is off.

![Stockbit](https://stockbit.com/images/logokotak.svg)
![](https://stockbit.com/icon/register/icon-google.svg)

Masuk dengan Google
![](https://stockbit.com/icon/register/icon-facebook.svg)

Masuk dengan Facebook

Atau
Email atau username
Password
![](https://stockbit.com/icon/register/icon-show.svg)
[Kendala Login?](https://stockbit.com/trouble-login/forgot-password)

Masuk

Belum punya akun? Daftar Sekarang

/login
```

Kesimpulan: halaman orderbook **dialihkan ke form login**. Tidak ada data orderbook
yang bisa diambil tanpa akun. Sesuai aturan, autentikasi **tidak** dilewati.
