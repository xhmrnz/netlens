<div align="center">

<img src="assets/icon.png" width="88" alt="Logo Pingcardia">

# Pingcardia

**Lebih dari sekadar ping. Langsung ketahuan di mana koneksimu bermasalah.**

Aplikasi pemantau jaringan yang ringan untuk Windows, dibuat dengan Rust.

[![Unduh](https://img.shields.io/github/v/release/xhmrnz/pingcardia?label=unduh&color=2ea043)](https://github.com/xhmrnz/pingcardia/releases/latest)
[![Lisensi: MIT](https://img.shields.io/badge/lisensi-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-edisi_2024-orange.svg)
![Windows](https://img.shields.io/badge/Windows-10_%7C_11-0078d4.svg)

[English](README.md) · **Bahasa Indonesia**

<sub>Dulu bernama NetLens. <a href="#pindah-dari-netlens">Apa yang berubah?</a></sub>

</div>

![Pingcardia menunjukkan paket hilang yang berawal di ISP](docs/overview.id.png)

<sub>Gambar ini memakai data contoh.</sub>

Aplikasi ping biasanya cuma menampilkan angka, sisanya kamu tebak sendiri. Pingcardia mengecek setiap titik yang dilewati
koneksimu, tiap detik, lalu langsung memberi tahu: **ada masalah atau tidak, di mana, sejak kapan, dan harus apa.**

## Kelebihan

- **Presisi.** Langsung disebut sumber masalahnya: komputermu, jaringan lokal, ISP, internet, atau servernya.
- **Jujur.** Ada router yang memang sering tidak membalas ping padahal sehat. Pingcardia menandainya "Aman diabaikan".
- **Serentak.** Bisa pantau banyak target sekaligus, lewat ping atau port TCP, IPv4 maupun IPv6.
- **Terekam.** Riwayat bisa dilihat sampai 30 hari ke belakang. Klik satu gangguan, grafiknya langsung lompat ke sana.
- **Kecepatan.** Ada tes download dan upload, plus info seberapa lemot koneksimu saat sedang dipakai penuh.
- **Bukti.** Simpan laporannya dan kirim ke ISP, atau ambil datanya untuk diolah di Excel.
- **Enteng.** Cuma satu file 8 MB dan memakai memori sekitar 40 MB. Tidak perlu instal, tidak perlu admin.
- **Dwibahasa.** Tersedia dalam bahasa Indonesia dan Inggris, bisa diganti kapan saja.
- **Privat.** Tanpa akun dan tanpa cloud. Semua riwayat disimpan di komputermu sendiri.

![Tabel rute per hop dengan paket hilang sepanjang waktu](docs/route.id.png)

<sub>Hop 1 dan 4 (abu-abu) sering tidak membalas ping, tapi koneksinya tetap lancar. Masalah aslinya baru mulai di hop 2.</sub>

## Cara pakai

1. **[Download Pingcardia.exe](https://github.com/xhmrnz/pingcardia/releases/latest/download/Pingcardia.exe)** (8 MB, untuk Windows 10 atau 11 64-bit).
2. Klik dua kali, langsung jalan.
3. Ketik alamat yang mau dipantau, misalnya `example.com` atau `192.168.1.10`. Untuk port TCP, tulis `server:443`.

> **Muncul "Windows protected your PC"?** Itu karena Pingcardia belum punya sertifikat berbayar. Klik **More info**, lalu
> **Run anyway**. Kalau mau memastikan filenya asli, jalankan perintah ini dan cocokkan hasilnya dengan kode SHA-256 di
> [halaman rilis](https://github.com/xhmrnz/pingcardia/releases/latest):
>
> ```powershell
> Get-FileHash Pingcardia.exe
> ```

Cuma mau lihat-lihat dulu? Buka dengan data contoh, tidak ada ping yang dikirim:

```powershell
.\Pingcardia.exe --demo
```

| Mau apa? | Caranya |
|---|---|
| Cari tahu sumber masalah | Klik **Diagnosis** di atas |
| Lihat kejadian sebelumnya | Geser grafik ke kanan, atau pilih rentang waktu |
| Perbesar grafik | Ctrl + roda mouse di atas grafik |
| Lapor ke ISP | Simpan > Laporan untuk ISP (HTML) |
| Olah data di Excel | Simpan > Data per menit (CSV) |
| Targetnya tidak membalas ping | Klik tombol **Ping** di kanan atas, ganti ke TCP |

Pingcardia tetap memantau saat jendelanya diperkecil, dan berhenti saat ditutup. Laporan tersimpan di `Documents\Pingcardia`.

### Pasang di komputer (opsional)

Klik ikon roda gigi, lalu **Pasang** di bagian **Program**. Pingcardia akan muncul di menu Start dan di daftar aplikasi
Windows. Tidak perlu admin, dan file yang tadi kamu download boleh dihapus.

- **Update:** download versi baru, tutup Pingcardia, buka file yang baru, lalu klik **Perbarui** di tempat yang sama.
- **Hapus:** lewat **Settings > Apps > Installed apps** di Windows, atau tombol **Hapus** di Pingcardia. Riwayatmu tidak
  ikut terhapus, kecuali kamu memilihnya.
- **Lewat skrip:** `Pingcardia.exe --install` dan `Pingcardia.exe --uninstall --quiet`. Kalau berhasil, exit code-nya 0.

### Pindah dari NetLens

Pingcardia adalah nama baru NetLens, mulai versi 0.4.0. Tutup NetLens, lalu buka Pingcardia. Target, setelan, dan
riwayatmu pindah sendiri. Kalau dulu NetLens kamu pasang, versi lamanya otomatis dicabut saat kamu memasang Pingcardia.
Laporan yang sudah tersimpan tetap ada di `Documents\NetLens`.

### Tes kecepatan

Klik **Tes kecepatan** di kiri bawah. Prosesnya sekitar 20 detik dan memakai kuota maksimal 300 MB, lebih sedikit kalau
internetmu lebih lambat. Hentikan dulu download lain supaya hasilnya akurat. Ping boleh jadi naik selama tes, itu wajar
karena koneksinya memang sedang dipakai penuh.

### Bahasa

Pertama kali dibuka, Pingcardia akan bertanya mau pakai bahasa apa. Kalau mau ganti, klik tombol **EN / ID** di kiri atas
atau buka Setelan. Pingcardia memberi saran bahasa dari setelan Region Windows. Info itu tidak dikirim ke mana pun.

## Cara kerjanya

```mermaid
flowchart TB
    P["Ping<br>ke semua target dan hop"] --> M["Statistik di memori<br>8 byte per ping"]
    T["Cek port TCP"] --> M
    L["Info koneksi<br>adapter, Wi-Fi, trafik"] --> D
    N["Info perangkat<br>nama dan pemilik jaringan"] --> D
    M --> D["Diagnosis"]
    D --> U["Tampilan"]
    M --> S["Riwayat (SQLite)"]
```

- **Semua hop dicek terus**, bukan sekali jalan seperti traceroute.
- **Semua ping diurus satu thread.** Pingcardia memakai fitur bawaan Windows ([`IcmpSendEcho2`][icmp]) yang bisa menangani
  ratusan ping sekaligus, jadi tetap hemat.
- **Diagnosisnya tidak asal tuduh.** Tiap hop dibandingkan dengan hop sesudahnya, lalu dicek apakah paketnya hilang di
  waktu yang sama. Trafik komputermu juga dilihat, siapa tahu koneksinya cuma sedang penuh.
- **Jawaban palsu ketahuan.** Kadang firewall, proxy, atau antivirus yang menjawab koneksi TCP, bukan servernya. Kalau
  itu terjadi, Pingcardia akan memberi tahu.

### Kenapa Rust?

- **Waktunya stabil.** Tidak ada garbage collector yang bisa bikin program berhenti sejenak saat sedang mengukur.
- **Lebih aman.** Ping, penyimpanan, dan tampilan jalan bersamaan, dan Rust menolak kode yang bisa membuat datanya saling
  bertabrakan. Bagian `unsafe` untuk memanggil Windows selalu diberi catatan kenapa itu aman.
- **Kecil.** Hasilnya satu file exe, tidak perlu browser atau runtime tambahan.

Tampilannya memakai [egui](https://github.com/emilk/egui), dan riwayatnya disimpan dengan [SQLite](https://sqlite.org).

## Seberapa ringan?

Pingcardia dan PingPlotter dijalankan bersamaan di PC Windows 11 yang sama, dengan ukuran jendela yang sama. Angkanya
rata-rata dari dua kali tes, Desember 2026:

| | Pingcardia 0.2.1 (waktu itu NetLens), **1 target** | PingPlotter Free 5.28.2, 1 target |
|---|---:|---:|
| Ukuran aplikasi | **8,4 MB**, 1 file | 137 MB, 341 file |
| Memori, jendela terbuka | **39 MB** | 196 MB |
| Memori, diperkecil | **38 MB** | 189 MB |
| CPU, jendela terbuka | **0,83%** | 2,23% |
| CPU, diperkecil | **0,60%** | 1,60% |

Persentase CPU ini dihitung dari **satu** inti. Di prosesor 6 inti 12 thread, 0,83% itu cuma sekitar 0,07% di Task Manager.

CPU-nya terpakai untuk ini (1 target, jendela terbuka):

| Pekerjaan | Porsi |
|---|---:|
| Driver grafis dan Windows | 45% |
| Ping ke target dan semua hop, tiap detik | 28% |
| Menggambar tampilan, tiap detik | 27% |

- **Memorinya tidak membengkak.** Dengan riwayat 30 hari penuh, hanya terpakai 50 MB untuk 1 target dan 66 MB untuk 3 target.
- **Tambah target tetap ringan.** Memorinya nyaris sama. CPU naik karena ping-nya lebih banyak: 1,55% untuk 3 target.

Ini tes singkat (35 sampai 40 detik) di satu komputer, jadi hasil di komputermu bisa berbeda. PingPlotter punya dua proses
dan angkanya sudah dijumlahkan, dengan setelan yang terpasang di PC itu. Angka CPU di halaman ini sebelum versi 0.2.1
terlalu rendah untuk kedua aplikasi karena cara ukurnya kurang teliti, dan sekarang sudah diperbaiki.

## Seberapa akurat?

| Yang dicek | Hasilnya |
|---|---|
| **Waktu ping**, dibandingkan dengan angka dari Windows untuk 181 balasan yang sama | Umumnya lebih tinggi 0,76 ms, paling jauh 1,8 ms. Sebagian karena Windows membulatkan angkanya ke milidetik. |
| **Paket hilang**, dibandingkan dengan skrip lain yang mem-ping 3 target yang sama di waktu yang sama | Pingcardia 0,9% (4 dari 452), skrip 1,4% (19 dari 1.350). Untuk data sesedikit ini, selisih segitu masih wajar. |

Supaya hasilnya bisa dipercaya:

- **Tidak gampang panik.** Satu ping hilang dari dua puluh belum dianggap gangguan. Pingcardia memakai hitungan statistik
  ([interval Wilson][wilson]) yang tetap masuk akal walau datanya masih sedikit.
- **Ping antar target tidak dikirim barengan.** Dulu semuanya dikirim di saat yang sama persis, jadi satu gangguan sesaat
  tercatat di semua target. Ini ketahuan dari perbandingan di atas dan sudah diperbaiki.
- **Pakai median dan P95, bukan rata-rata.** Jadi satu lonjakan tidak merusak gambaran keseluruhan.

## Riset di baliknya

Sebelum dibuat, Pingcardia belajar dulu dari aplikasi yang sudah ada dan dari kesalahan umum saat membaca traceroute.

| Sumber | Pelajarannya | Di Pingcardia |
|---|---|---|
| [APNIC: cara membaca traceroute atau MTR][apnic] | Paket hilang di tengah jalan baru jadi masalah kalau berlanjut sampai tujuan | Tiap hop dinilai dengan melihat hop sesudahnya |
| [Perbandingan edisi PingPlotter][pp] | Aplikasinya bagus, tapi versi gratisnya cuma 1 target, riwayat 10 menit, tanpa notifikasi | Banyak target, riwayat 30 hari, dan notifikasi, semuanya gratis |
| [Manual PingPlotter: paket TCP][pptcp] | Pelacakan TCP di Windows butuh layanan tambahan atau Npcap | Memakai koneksi TCP biasa, tidak perlu memasang apa-apa |
| [SmokePing: membaca grafik][smoke] | Lebih baik tampilkan sebaran ping, bukan cuma satu garis | Garis median, plus area dari nilai terendah sampai P95 |
| [WinMTR di SourceForge][winmtr] | Tabel langsungnya berguna, tapi halamannya terakhir diperbarui 2013 | Tabel per hop tetap ada, ditambah riwayat |
| [Microsoft: IcmpSendEcho2][icmp] | Satu thread bisa mengurus banyak ping | Jadi dasar cara Pingcardia mengirim ping |
| [Team Cymru: pemetaan IP ke ASN][cymru] | Pemilik jaringan bisa dicari lewat DNS | Menampilkan perusahaan pemilik tiap hop publik |

Info edisi PingPlotter dicek Desember 2026 dan bisa berubah. Pingcardia tidak ada hubungannya dengan proyek-proyek di atas,
dan nama produknya milik pemilik masing-masing.

## Yang belum bisa

- Hanya untuk Windows 10 (versi 2004 ke atas) dan Windows 11. Belum ada versi macOS atau Linux.
- Baru ada bahasa Indonesia dan Inggris. [Mau bantu tambah bahasa lain? Silakan](CONTRIBUTING.id.md).
- Mode TCP hanya untuk targetnya. Hop di tengah tetap dicek dengan ping.
- Belum pernah dites di kondisi nyata: sinyal Wi-Fi, IPv6 di jaringan sungguhan, dan notifikasi Windows.
- Kalau melihat rentang di atas 3 jam, median dan P95 dihitung dari ringkasan per menit, jadi angkanya perkiraan.
- Detail tiap ping disimpan 14 hari. Setelah itu tinggal ringkasan per menit, bawaannya sampai 90 hari.
- Kesimpulan Pingcardia dibuat dari hasil pengukuran, jadi tetap bisa keliru. Kalau mau komplain resmi, sertakan laporannya.

## Privasi

- Tanpa akun, tanpa pelacakan, tanpa cloud. Riwayatmu ada di `%LOCALAPPDATA%\Pingcardia`.
- **Cek dulu sebelum membagikan laporan atau riwayat.** Isinya ada alamat target, router, nama perangkat, dan ISP-mu.
- **Cek pembaruan** cuma membaca nomor versi di GitHub, dan hanya jalan kalau kamu klik.
- **Tes kecepatan** memakai server Cloudflare, dan hanya jalan kalau kamu klik. Yang dikirim cuma data acak, tapi
  Cloudflare bisa melihat IP publikmu, sama seperti saat kamu membuka situs web.
- Nama perangkat dicari lewat DNS yang dipakai komputermu, termasuk untuk alamat lokal.
- Pemilik IP publik dicari lewat DNS Team Cymru. Kalau tidak mau, matikan di Setelan.

## Build sendiri

Bagian ini hanya untuk yang mau mengubah kodenya. Kamu butuh [Rust](https://rustup.rs) dan GCC dari WinLibs, tidak perlu
Visual Studio.

```powershell
winget install Rustlang.Rustup BrechtSanders.WinLibs.POSIX.UCRT
```

```powershell
rustup default stable-x86_64-pc-windows-gnu
```

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

Skrip ini menjalankan semua tes, lalu menaruh hasilnya di `dist\Pingcardia.exe`. Rust biasanya ikut menyimpan lokasi folder
dan nama pengguna Windows-mu di dalam exe, dan skrip ini menyamarkannya.

## Ikut mengembangkan

Pingcardia open source, jadi siapa pun boleh belajar dari kodenya dan ikut memperbaikinya. Lapor bug, bantu terjemahan, kasih
ide, atau kirim kode, semuanya diterima. Pemula juga boleh. Mulai dari [panduan kontribusi](CONTRIBUTING.id.md).

## Lisensi

[MIT](LICENSE). Bebas dipakai, dipelajari, diubah, dan dibagikan.

[icmp]: https://learn.microsoft.com/en-us/windows/win32/api/icmpapi/nf-icmpapi-icmpsendecho2
[wilson]: https://en.wikipedia.org/wiki/Binomial_proportion_confidence_interval
[apnic]: https://blog.apnic.net/2022/03/28/how-to-properly-interpret-a-traceroute-or-mtr
[pp]: https://www.pingman.com/prodcomparison.php
[pptcp]: https://www.pingplotter.com/manual/tcp-packets/
[smoke]: https://oss.oetiker.ch/smokeping/doc/reading.en.html
[winmtr]: https://sourceforge.net/projects/winmtr/
[cymru]: https://www.team-cymru.com/ip-asn-mapping
