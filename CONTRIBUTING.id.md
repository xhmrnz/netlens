# Ikut mengembangkan NetLens

[English](CONTRIBUTING.md) · **Bahasa Indonesia**

Terima kasih sudah mau membantu. Anda tidak harus mahir Rust: laporan bug, terjemahan, dan kalimat yang lebih jelas sama berharganya dengan kode.

## Cara membantu

- **Laporkan bug.** Buka issue berisi apa yang Anda lakukan, yang diharapkan, dan yang terjadi, serta versi Windows Anda.
- **Uji yang belum sempat kami uji.** Pembacaan sinyal Wi-Fi dan IPv6 di jaringan nyata masih perlu penguji.
- **Sempurnakan atau tambah bahasa.** Teks Inggris dan Indonesia ditulis berdampingan di kode, seperti `t!("Save", "Simpan")`.
  Memperbaiki kalimat adalah langkah awal yang mudah. Untuk bahasa baru, buka issue dulu karena makronya perlu diperluas.
- **Sempurnakan diagnosisnya.** Bila kesimpulan NetLens keliru, ceritakan jalurnya dan paket hilang di tiap hop.

> **Jaga privasi Anda.** Laporan, gambar layar, dan `netlens.db` memuat alamat, nama perangkat, dan ISP Anda.
> Hapus dulu, atau tunjukkan masalahnya dengan `--demo`.

## Persiapan

Ikuti bagian [Membangun](README.id.md#membangun) sekali saja. Bila `cargo` tidak menemukan `gcc` atau `windres`, buka terminal baru. Untuk sehari-hari:

| Perintah | Kegunaan |
|---|---|
| `cargo run -- --demo` | Membuka aplikasi dengan data contoh, tanpa trafik jaringan |
| `cargo run` | Membuka aplikasi sungguhan |
| `cargo test` | Menjalankan semua tes |
| `cargo clippy --all-targets` | Memeriksa kesalahan umum |
| `cargo run -- --demo --shot gambar.png 6 0` | Menyimpan gambar setelah 6 detik tanpa menampilkan jendela |
| `cargo run -- --demo --lang id` | Memaksa bahasa: `en`, `id`, atau `ask` untuk pertanyaan saat pertama dibuka |
| `cargo run -- --check example.com 20 --data data-uji` | Mengukur 20 detik di terminal |

Pakai `build.ps1` untuk exe yang akan dibagikan. `cargo build --release` biasa menyimpan nama pengguna Windows Anda di dalamnya.

## Isi kode

| Berkas | Isi |
|---|---|
| `src/probe/icmp.rs`, `src/probe/tcp.rs` | Mengirim probe dan mengukur waktu balasan |
| `src/engine.rs` | Jadwal, penelusuran rute, pencatatan gangguan |
| `src/stats.rs` | Statistik dan penyimpanan di memori |
| `src/diagnose.rs`, `src/view.rs` | Mengubah pengukuran menjadi kesimpulan |
| `src/names.rs`, `src/link.rs` | Nama perangkat, pemilik jaringan, koneksi komputer ini |
| `src/store.rs`, `src/report.rs` | Riwayat SQLite, ekspor HTML dan CSV |
| `src/ui/` | Tampilan dan grafik |
| `src/ui/panels.rs` | Jendela Setelan, Tentang, dan dialog |
| `src/about.rs` | Jendela Tentang dan cek pembaruan (membaca `version` di `Cargo.toml` cabang `main`, jadi naikkan setiap rilis) |
| `src/speed.rs`, `src/http.rs` | Tes kecepatan, dan HTTPS lewat Windows |
| `src/lang.rs` | Bahasa dan deteksi lokasi |
| `src/demo.rs` | Data contoh |

Baru mengenal kodenya? Mulai dari `src/diagnose.rs`. Isinya logika biasa tanpa panggilan Windows, dan tesnya mudah dibaca sebagai contoh.

## Mengirim perubahan

1. Fork repo ini dan buat branch baru.
2. Satu pull request untuk satu topik. Untuk perubahan besar, buka issue dulu.
3. Tambahkan tes bila perilakunya berubah, terutama di bagian diagnosis.
4. Pastikan `cargo test` dan `cargo clippy --all-targets` lulus tanpa peringatan.
5. Jelaskan apa yang berubah dan alasannya. Sertakan gambar `--demo` untuk perubahan tampilan.

Aturan kecil:

- Setiap blok `unsafe` wajib punya komentar `// SAFETY:`.
- Pakai alamat khusus dokumentasi di tes dan contoh: `192.0.2.x`, `198.51.100.x`, `203.0.113.x`, `example.com`.
- Tulis setiap teks tampilan dalam dua bahasa dengan `t!` atau `tf!`. Harus singkat dan tanpa istilah rumit.
- Komentar kode saat ini berbahasa Indonesia. Bahasa Inggris juga boleh.
- Bila mengubah `README.md`, perbarui juga `README.id.md`, atau tulis di pull request bahwa terjemahannya perlu disusulkan.

Mohon saling menghargai dan bersabar. Dengan berkontribusi, Anda setuju karya Anda dirilis dengan [Lisensi MIT](LICENSE).
