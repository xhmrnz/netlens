# Ikut mengembangkan Pingcardia

[English](CONTRIBUTING.md) · **Bahasa Indonesia**

Makasih sudah mau bantu! Tidak harus jago Rust. Lapor bug, bantu terjemahan, atau merapikan kalimat juga sama berharganya.

## Bisa bantu apa?

- **Lapor bug.** Buka issue, ceritakan apa yang kamu lakukan, harusnya bagaimana, dan yang terjadi apa. Tulis juga versi Windows-mu.
- **Tes yang belum sempat dites.** Sinyal Wi-Fi dan IPv6 di jaringan sungguhan masih butuh orang untuk mencobanya.
- **Perbaiki atau tambah bahasa.** Teks Inggris dan Indonesia ditulis bersebelahan di kode, contohnya `t!("Save", "Simpan")`.
  Memperbaiki kalimat cocok untuk kontribusi pertama. Kalau mau menambah bahasa baru, buka issue dulu karena makronya perlu diubah.
- **Perbaiki diagnosisnya.** Kalau kesimpulan Pingcardia salah, ceritakan jalurnya dan berapa paket yang hilang di tiap hop.

> **Jaga privasimu.** Laporan, screenshot, dan file `pingcardia.db` berisi alamat, nama perangkat, dan ISP-mu.
> Hapus dulu bagian itu, atau tunjukkan masalahnya dengan `--demo`.

## Persiapan

Ikuti bagian [Build sendiri](README.id.md#build-sendiri), cukup sekali. Kalau `cargo` tidak menemukan `gcc` atau `windres`, buka terminal baru. Perintah yang sering dipakai:

| Perintah | Gunanya |
|---|---|
| `cargo run -- --demo` | Buka aplikasi dengan data contoh, tanpa mengirim ping |
| `cargo run` | Buka aplikasi seperti biasa |
| `cargo test` | Jalankan semua tes |
| `cargo clippy --all-targets` | Cek kesalahan umum di kode |
| `cargo run -- --demo --shot gambar.png 6 0` | Ambil screenshot setelah 6 detik, tanpa memunculkan jendela |
| `cargo run -- --demo --lang id` | Pilih bahasa: `en`, `id`, atau `ask` untuk memunculkan pertanyaan bahasa |
| `cargo run -- --check example.com 20 --data data-uji` | Ukur selama 20 detik langsung di terminal |

Kalau exe-nya mau dibagikan, pakai `build.ps1`. Hasil `cargo build --release` biasa masih menyimpan nama pengguna Windows-mu.

## Isi kode

| File | Isinya |
|---|---|
| `src/probe/icmp.rs`, `src/probe/tcp.rs` | Mengirim ping dan cek TCP, lalu mengukur waktunya |
| `src/engine.rs` | Jadwal ping, pencarian rute, dan pencatatan gangguan |
| `src/stats.rs` | Statistik dan data di memori |
| `src/diagnose.rs`, `src/view.rs` | Mengubah hasil pengukuran jadi kesimpulan |
| `src/names.rs`, `src/link.rs` | Nama perangkat, pemilik jaringan, dan info koneksi komputer |
| `src/store.rs`, `src/report.rs` | Riwayat SQLite, laporan HTML, dan CSV |
| `src/ui/` | Tampilan dan grafik |
| `src/ui/panels.rs` | Jendela Setelan, Tentang, dan dialog |
| `src/install.rs`, `src/ui/remove.rs` | Pasang, perbarui, dan hapus Pingcardia di Windows |
| `src/about.rs` | Info versi dan cek pembaruan. Yang dibaca adalah `version` di `Cargo.toml` branch `main`, jadi naikkan tiap rilis |
| `src/speed.rs`, `src/http.rs` | Tes kecepatan, dan HTTPS lewat Windows |
| `src/lang.rs` | Bahasa dan deteksi lokasi |
| `src/demo.rs` | Data contoh |

Baru pertama lihat kodenya? Mulai dari `src/diagnose.rs`. Isinya logika biasa, tidak ada urusan dengan Windows, dan tesnya gampang dibaca.

## Mengirim perubahan

1. Fork repo ini, lalu buat branch baru.
2. Satu pull request untuk satu topik. Kalau perubahannya besar, buka issue dulu.
3. Kalau cara kerjanya berubah, tambahkan tes, terutama di bagian diagnosis.
4. Pastikan `cargo test` dan `cargo clippy --all-targets` lulus tanpa peringatan.
5. Jelaskan apa yang diubah dan kenapa. Kalau tampilannya berubah, sertakan screenshot `--demo`.

Aturan kecilnya:

- Tiap blok `unsafe` harus punya komentar `// SAFETY:`.
- Untuk tes dan contoh, pakai alamat khusus dokumentasi: `192.0.2.x`, `198.51.100.x`, `203.0.113.x`, `example.com`.
- Semua teks di tampilan ditulis dalam dua bahasa dengan `t!` atau `tf!`. Buat singkat dan gampang dimengerti.
- Komentar di kode sekarang berbahasa Indonesia. Pakai bahasa Inggris juga boleh.
- Kalau mengubah `README.md`, ubah juga `README.id.md`. Kalau tidak bisa, tulis di pull request supaya terjemahannya disusulkan.

Tolong saling menghargai dan sabar, ya. Dengan ikut berkontribusi, kamu setuju karyamu dirilis dengan [Lisensi MIT](LICENSE).
