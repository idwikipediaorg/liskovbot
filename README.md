# LiskovBot

LiskovBot adalah kumpulan bot Wikipedia yang ditulis dalam Rust. Proyek ini
menggunakan satu Cargo workspace, tetapi setiap bot tetap berupa program
terpisah agar dapat dikompilasi, dijalankan, dan dirawat secara independen.
Konfigurasi dan komunikasi dengan MediaWiki API digunakan bersama oleh semua
bot.

> **Uji di Test Wikipedia terlebih dahulu.** Bot dapat menyunting atau membuat
> halaman secara otomatis. Jangan menjalankannya menggunakan akun atau
> konfigurasi Wikipedia produksi sebelum perilakunya diuji dan diperiksa.

## Komponen

| Paket | Program | Tugas |
|---|---|---|
| `archive` | `archive` | Mengarsipkan permintaan perhatian pengurus (PPP) yang memiliki penanda penyelesaian, permintaan perlindungan halaman (PPH) yang statusnya memenuhi daftar arsip, dan bagian halaman pembicaraan pengguna yang cukup lama. |
| `clerk` | `clerk` | Membersihkan laporan IPTV/UAA yang telah selesai lebih lama daripada batas usia; menambahkan catatan saat pengguna yang dilaporkan sedang diblokir; dan memeriksa permintaan Peningkatan/Pengurangan perlindungan halaman. |
| `defcon` | `defcon` | Menghitung suntingan terbaru yang komentar suntingannya cocok dengan kata kunci revert vandalisme, lalu memperbarui tingkat DEFCON. |
| `sandbox` | `sandbox` | Mengganti isi halaman bak pasir dengan pesan petunjuk jika revisi terbaru sudah berumur setidaknya 15 menit. |
| `main` | — | Pustaka bersama bernama `bot-common`: pemuatan konfigurasi, sesi MediaWiki API, dan fungsi yang dipakai oleh keempat program. Paket ini bukan bot yang dijalankan sendiri. |

### Cara kerja `archive`

- **PPP:** bagian yang memuat nilai `section_whitelist` pada konfigurasi dipindahkan ke subhalaman arsip tahunan, misalnya `.../Arsip/2026`, hanya jika timestamp berbahasa Indonesia di bagian menunjukkan umur setidaknya `minimum_age_hours`. Bagian tanpa timestamp atau yang belum mencapai batas usia tetap di halaman aktif. Nilai contoh batas usia 6 jam.
- **PPH:** hanya status dalam `status_whitelist` yang dapat diarsipkan, status dalam `status_blacklist` selalu dikecualikan, dan bagian harus memiliki timestamp yang menunjukkan permohonan telah berumur setidaknya `minimum_age_hours`. Jika timestamp tidak ditemukan, bagian tetap di halaman aktif. Nilai contoh batas usia adalah 12 jam, sama dengan batas usia laporan selesai IPTV/UAA; arsip dibuat per tahun.
### Cara kerja `clerk`

- **IPTV/UAA:** laporan selesai baru dihapus setelah timestamp catatan penyelesaiannya melewati `max_age_hours` (nilai contoh: 12 jam), bukan segera setelah diberi catatan. Untuk laporan yang belum selesai, bot memeriksa status blok pengguna melalui API pengguna MediaWiki, bukan melalui log pemblokiran. Jika masih diblokir, bot menambahkan satu catatan:
  `*:{{Clerk-Note-bot}} {{IPTV|blocked}} oleh <pemblokir>. ~~~~`
- **PPH Peningkatan/Pengurangan:** bot membaca dua entri log perlindungan terbaru untuk halaman yang dilaporkan dan membandingkan tingkat perlindungannya: `none` < `autoconfirmed` < `extendedconfirmed` < `sysop`. Peningkatan ditandai selesai jika tingkat terbaru naik dan perlindungannya masih aktif. Pengurangan ditandai selesai jika tingkatnya turun atau perlindungan dicabut. Perlindungan yang sudah kedaluwarsa dihitung sebagai `none`. Bot menambahkan catatan penyelesaian dan memperbarui status menjadi `done`.

### Cara kerja `sandbox`

Cleaner memeriksa `Wikipedia:Bak pasir` setiap lima menit. Jika revisi terbaru
berumur sedikitnya 15 menit dan isi halaman belum berupa pesan bersih, cleaner
menggantinya dengan:

```html
<!-- Silahkan gunakan bak pasir ini. Halaman akan dibersihkan secara otomatis oleh bot -->
```

Pengeditan menggunakan ID revisi terbaru sebagai `baserevid` agar perubahan
baru yang terjadi setelah pemeriksaan tidak tertimpa.

### Cara kerja `defcon`

Setiap `interval_minutes`, bot mengambil perubahan terbaru pada rentang waktu
tersebut. Komentar yang memuat kata kunci di `vandalism_keywords` dihitung,
kecuali jika juga memuat kata kunci di `not_vandalism_keywords`. Jumlah revert
dibagi lama interval untuk memperoleh RPM; nilai RPM kemudian dipetakan ke
tingkat DEFCON dan dimasukkan ke `template`. Ambang RPM berada di kode bot,
sedangkan interval, halaman tujuan, kata kunci, dan templatanya berada di
konfigurasi.

## Persiapan

Perlu Rust toolchain yang mendukung **Rust 2024 Edition** (Rust 1.85 atau yang
lebih baru) dan Cargo. Periksa instalasi:

```sh
rustc --version
cargo --version
```

Salin berkas contoh konfigurasi ke root repositori:

```sh
cp config.json.example config.json
```

Lalu ubah `config.json`:

1. Isi `wiki.url`, `wiki.username`, dan `wiki.password` dengan endpoint API dan
   kredensial akun bot yang memang diizinkan untuk menyunting wiki tersebut.
2. Periksa serta sesuaikan halaman, interval, kata kunci, dan templatanya.
3. Untuk uji, arahkan endpoint ke Test Wikipedia dan gunakan nama halaman uji
   yang memang tersedia di sana (lihat bagian berikut).

`config.json` sengaja diabaikan oleh Git agar kredensial tidak ikut tersimpan
atau terkirim ke repositori. Jangan menaruh kata sandi akun pribadi atau
kredensial produksi dalam konfigurasi pengujian.

## Pengujian di Test Wikipedia

Gunakan **Test Wikipedia**: `https://test.wikipedia.org`. Sebelum menjalankan
program, ubah `wiki.url` pada `config.json` menjadi:

```json
"url": "https://test.wikipedia.org/w/api.php"
```

Gunakan akun pengujian yang sesuai dan pastikan akun tersebut dapat masuk serta
memiliki hak yang diperlukan untuk menyunting di Test Wikipedia. Kemudian:

- Ganti semua nilai halaman tujuan di `bots` dengan halaman uji yang memang
  ada atau boleh dibuat di Test Wikipedia. Jangan biarkan judul halaman
  Wikipedia bahasa Indonesia dari konfigurasi contoh tanpa memeriksa
  keberadaannya di wiki pengujian.
- Buat contoh laporan uji untuk IPTV/UAA dan PPH, serta halaman arsip/DEFCON
  uji bila diperlukan. Periksa hasil suntingan dan ringkasan suntingannya
  secara manual.
- Mulai dengan satu bot saja. Ketiga program berjalan terus-menerus dan
  mengulang sesuai intervalnya; hentikan dengan `Ctrl+C`.
- Setelah pengujian, jangan arahkan bot kembali ke Wikipedia produksi sampai
  konfigurasi dan hasil suntingan diperiksa dengan saksama.

Program belum memiliki mode simulasi (*dry run*). Menjalankannya dengan
endpoint Test Wikipedia tetap dapat membuat atau mengubah halaman di wiki
tersebut.

## Kompilasi dan pemeriksaan

Dari root repositori:

```sh
# Kompilasi semua paket dan bot
cargo build --workspace

# Jalankan test otomatis
cargo test --workspace

# Pemeriksaan lint yang ketat
cargo clippy --workspace --all-targets -- -D warnings
```

Jalankan bot yang ingin diuji satu per satu:

```sh
cargo run -p archive
cargo run -p clerk
cargo run -p defcon
cargo run -p sandbox
```

Perintah `cargo run` menggunakan profil pengembangan. Untuk menjalankan biner
hasil kompilasi rilis, gunakan:

```sh
cargo build --release --workspace
./target/release/archive
./target/release/clerk
./target/release/defcon
./target/release/sandbox
```

### Biner Linux statis (tanpa dependensi `ldd`)

Untuk membuat biner Linux x86_64 statis yang tidak membutuhkan OpenSSL atau
pustaka sistem dinamis, gunakan target musl:

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --release --workspace --target x86_64-unknown-linux-musl
```

Toolchain linker `x86_64-linux-musl-gcc` juga harus tersedia di sistem build.
Pada Debian/Ubuntu, paket yang menyediakannya biasanya bernama
`musl-tools`. Hasil kompilasi ada di:

```text
target/x86_64-unknown-linux-musl/release/archive
target/x86_64-unknown-linux-musl/release/clerk
target/x86_64-unknown-linux-musl/release/defcon
target/x86_64-unknown-linux-musl/release/sandbox
```

Pastikan hasilnya tidak memiliki dependensi dinamis:

```sh
ldd target/x86_64-unknown-linux-musl/release/archive
ldd target/x86_64-unknown-linux-musl/release/clerk
ldd target/x86_64-unknown-linux-musl/release/defcon
ldd target/x86_64-unknown-linux-musl/release/sandbox
```

`ldd` seharusnya melaporkan `not a dynamic executable`. Biner ini ditujukan
untuk Linux x86_64; gunakan target dan linker yang sesuai jika membangun untuk
arsitektur atau sistem operasi lain.

Semua perintah harus dijalankan dari root repositori karena program membaca
`config.json` berdasarkan direktori kerja saat ini. Jalankan satu bot dengan
perintahnya sendiri; jangan menjalankan paket `main` karena paket tersebut
hanya pustaka bersama.

Pada konfigurasi contoh, seluruh siklus selain DEFCON berjalan setiap lima
menit. Clerk menggunakan `interval_seconds: 300`; PPP, PPH, dan sandbox
menggunakan `interval_minutes: 5`. Konfigurasi lama untuk PPH dan sandbox yang
menggunakan `interval_seconds` masih didukung. Interval DEFCON mengikuti nilai tersendiri pada
`bots.defcon.interval_minutes`. Jika sudah membuat `config.json`, sesuaikan
nilainya secara terpisah karena bot membaca berkas lokal tersebut, bukan
`config.json.example`.

## Operasional dan pemecahan masalah

- Bot melakukan login ke MediaWiki saat mulai, lalu menjalankan siklus tugas
  berulang sesuai interval konfigurasi.
- Kesalahan pada suatu siklus ditulis ke stderr; program mencoba lagi pada
  siklus berikutnya. Hentikan proses dengan `Ctrl+C`.
- Jika login atau permintaan API gagal, pastikan endpoint benar, akun dapat
  masuk ke wiki tersebut, kredensial benar, dan hak akses akun cukup.
