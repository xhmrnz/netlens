<div align="center">

<img src="assets/icon.png" width="88" alt="Logo NetLens">

# NetLens

**Melihat lebih jauh dari sekadar ping, tepat di titik koneksi Anda terganggu.**

Pemantau jaringan yang ringan untuk Windows, ditulis dengan Rust.

[![Unduh](https://img.shields.io/github/v/release/xhmrnz/netlens?label=unduh&color=2ea043)](https://github.com/xhmrnz/netlens/releases/latest)
[![Lisensi: MIT](https://img.shields.io/badge/lisensi-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-edisi_2024-orange.svg)
![Windows](https://img.shields.io/badge/Windows-10_%7C_11-0078d4.svg)

[English](README.md) · **Bahasa Indonesia**

</div>

![NetLens menunjukkan paket hilang yang berawal di ISP](docs/overview.id.png)

<sub>Mode demo dengan data contoh.</sub>

Kebanyakan alat ping memberi angka, lalu Anda sendiri yang harus menafsirkannya. NetLens mengukur setiap router antara
Anda dan target, sekali per detik, lalu mengubahnya menjadi jawaban: **apakah ada masalah, di mana, kapan terjadinya,
dan apa yang bisa dilakukan.**

## Kelebihan

- **Presisi.** Menyebut bagian jalur yang bermasalah: komputer ini, jaringan lokal, ISP, internet, atau target.
- **Jujur.** Router yang hanya membatasi balasan ping ditandai "Aman diabaikan", bukan disalahkan.
- **Serentak.** Pantau banyak target sekaligus, lewat ping atau port TCP, di IPv4 maupun IPv6.
- **Terekam.** Riwayat tersimpan sampai 30 hari. Geser, perbesar, atau klik gangguan untuk melompat ke waktunya.
- **Kecepatan.** Tes laju unduh dan unggah, sekaligus lihat seberapa besar latensi naik saat jaringan sibuk.
- **Bukti.** Ekspor laporan HTML yang bisa dibaca ISP Anda, atau CSV untuk Excel.
- **Enteng.** Satu file 8 MB dengan memori sekitar 40 MB. Bisa langsung dipakai tanpa instalasi, hak admin, atau driver paket.
- **Dwibahasa.** Inggris dan Indonesia. Anda memilih saat pertama dibuka dan bisa menggantinya kapan saja.
- **Privat.** Tanpa akun, telemetri, atau cloud. Riwayat tetap di komputer Anda.

![Tabel rute per hop dengan paket hilang sepanjang waktu](docs/route.id.png)

<sub>Hop 1 dan 4 terus kehilangan balasan tetapi trafiknya tetap lewat, jadi diberi warna abu-abu. Masalah sebenarnya mulai di hop 2.</sub>

## Mencoba

1. **[Unduh NetLens.exe](https://github.com/xhmrnz/netlens/releases/latest/download/NetLens.exe)** (8 MB, Windows 10 atau 11 versi 64-bit).
2. Klik dua kali. NetLens langsung jalan tanpa perlu dipasang.
3. Ketik alamat seperti `example.com`, `192.168.1.10`, atau `server:443` untuk TCP.

> **Windows mungkin menampilkan "Windows protected your PC".** NetLens belum ditandatangani dengan sertifikat
> berbayar. Klik **More info**, lalu **Run anyway**. Untuk memeriksa file dulu, cocokkan SHA-256-nya dengan yang
> tertulis di [halaman rilis](https://github.com/xhmrnz/netlens/releases/latest):
>
> ```powershell
> Get-FileHash NetLens.exe
> ```

Untuk melihat-lihat tanpa mengirim apa pun ke jaringan Anda, buka dengan data contoh:

```powershell
.\NetLens.exe --demo
```

| Yang ingin dilakukan | Caranya |
|---|---|
| Mengetahui letak masalah | Klik **Diagnosis** di atas. Hasilnya tersembunyi sampai Anda memintanya |
| Melihat masa lalu | Geser grafik ke kanan, atau pilih rentang waktu |
| Memperbesar grafik | Ctrl + roda mouse di atas grafik |
| Mengirim bukti ke ISP | Simpan > Laporan untuk ISP (HTML) |
| Mengolah angka di Excel | Simpan > Data per menit (CSV) |
| Target memblokir ping | Klik tombol "Ping" di kanan atas, ganti ke TCP |

Pemantauan tetap berjalan saat jendela diperkecil, dan berhenti saat jendela ditutup. Laporan disimpan di `Documents\NetLens`.

### Memasang (opsional)

Klik ikon roda gigi, lalu **Pasang** di bagian **Program**. NetLens akan muncul di menu Start dan daftar aplikasi Windows,
hanya untuk akun Anda dan tanpa hak admin. Setelah itu file unduhannya boleh dihapus.

- **Memperbarui:** unduh versi baru, tutup NetLens, buka file barunya, lalu klik **Perbarui** di tempat yang sama.
- **Menghapus:** lewat **Settings > Apps > Installed apps** di Windows, atau **Hapus** di NetLens. Riwayat tetap ada,
  kecuali Anda memilih untuk ikut menghapusnya.
- **Lewat skrip:** `NetLens.exe --install` dan `NetLens.exe --uninstall --quiet`. Kode keluar 0 berarti berhasil.

### Tes kecepatan

Klik **Tes kecepatan** di kartu koneksi kiri bawah. Tesnya sekitar 20 detik dan memakai kuota paling banyak 300 MB, lebih
sedikit di jaringan yang lebih lambat. Jeda dulu unduhan lain. Latensi ke target bisa naik selama tes, karena jaringannya
memang sengaja dipenuhi.

### Bahasa

Saat pertama dibuka, NetLens menanyakan bahasa yang ingin Anda pakai, Inggris atau Indonesia. Region di setelan Windows
hanya dipakai untuk menandai saran, dan tidak ada yang berubah sebelum Anda memilih. Untuk menggantinya nanti, pakai
tombol **EN / ID** di kiri atas atau Setelan. Region hanya dibaca di komputer Anda dan tidak dikirim ke mana pun.

## Inti aplikasi

```mermaid
flowchart TB
    P["Thread probe<br>ICMP, semua target dan hop"] --> M["Statistik di memori<br>8 byte per sampel"]
    T["Thread TCP<br>waktu jabat tangan"] --> M
    L["Pembaca koneksi<br>adapter, Wi-Fi, trafik"] --> D
    N["Pekerja DNS<br>nama, pemilik jaringan"] --> D
    M --> D["Mesin diagnosis"]
    D --> U["Tampilan digambar GPU"]
    M --> S["Riwayat SQLite"]
```

- **Satu thread untuk semua probe.** NetLens memakai API ICMP Windows yang asinkron ([`IcmpSendEcho2`][icmp]), jadi
  ratusan probe bisa berjalan tanpa satu thread untuk masing-masing.
- **Setiap hop diukur terus-menerus**, bukan sekali seperti traceroute.
- **Mesin diagnosis** membandingkan setiap hop dengan semua yang ada di belakangnya, memeriksa apakah paketnya hilang
  pada waktu yang sama, dan melihat trafik Anda sendiri untuk mengenali koneksi yang sedang penuh.
- **Jawaban TCP diuji keasliannya.** Firewall, proxy, atau antivirus kadang menjawab atas nama target. NetLens
  mendeteksinya dan memberi tahu bahwa angkanya bukan dari target.

### Mengapa Rust

- **Waktu yang stabil.** Tidak ada garbage collector yang bisa menghentikan program di tengah pengukuran.
- **Aman berjalan paralel.** Probe, DNS, penyimpanan, dan tampilan berjalan bersamaan, dan compiler menolak data race di
  kode safe. Blok `unsafe` yang memanggil Windows diberi komentar alasan keamanannya.
- **Kecil dan native.** Hasilnya satu file exe, tanpa mesin browser atau runtime tambahan.

Tampilannya memakai [egui](https://github.com/emilk/egui), dan riwayat disimpan di [SQLite](https://sqlite.org).

## Seberapa ringan?

Rata-rata dua kali pengukuran, berdampingan di PC Windows 11 yang sama dengan ukuran jendela yang sama, Desember 2026:

| | NetLens 0.2.1, **1 target** | PingPlotter Free 5.28.2, 1 target |
|---|---:|---:|
| Ukuran di penyimpanan | **8,4 MB**, 1 file | 137 MB, 341 file |
| Memori privat, jendela terbuka | **39 MB** | 196 MB |
| Memori privat, diperkecil | **38 MB** | 189 MB |
| CPU, jendela terbuka | **0,83%** | 2,23% |
| CPU, diperkecil | **0,60%** | 1,60% |

CPU dihitung dari **satu** inti. Di prosesor 6 inti 12 thread, 0,83% setara sekitar 0,07% di Task Manager.

Untuk apa saja CPU NetLens dipakai, dengan 1 target dan jendela terbuka:

| Pekerjaan | Porsi |
|---|---:|
| Driver grafis dan Windows | 45% |
| Mengirim dan mengukur ping, ke target dan setiap hop, sekali per detik | 28% |
| Menggambar jendela, sekali per detik | 27% |

- **Memorinya terbatas.** Dengan riwayat 30 hari penuh, terpakai 50 MB untuk 1 target dan 66 MB untuk 3 target.
- **Menambah target hampir tidak menambah memori.** Yang bertambah adalah CPU, karena setiap target punya ping
  sendiri: 1,55% dengan 3 target.

Angka PingPlotter adalah jumlah dua prosesnya, dengan setelan yang ada di PC tersebut. Tiap pengukuran berlangsung 35
sampai 40 detik di satu komputer, jadi anggap sebagai gambaran. Halaman ini sebelum versi 0.2.1 menampilkan CPU yang lebih
rendah untuk kedua aplikasi, karena cara ukurnya melewatkan pekerjaan yang sangat singkat. Angka sekarang menghitung
siklus prosesor.

## Seberapa akurat?

| Pemeriksaan | Hasil |
|---|---|
| **Waktu**, terhadap angka Windows untuk 181 balasan yang sama | Median lebih tinggi 0,76 ms, paling jauh 1,8 ms. Windows hanya memberi milidetik bulat, dan itu menjelaskan sebagian selisihnya. |
| **Paket hilang**, terhadap skrip terpisah yang mem-ping 3 target yang sama pada waktu yang sama | NetLens 0,9% (4 dari 452), skrip 1,4% (19 dari 1.350). Selisihnya masih dalam batas kebetulan untuk sampel sekecil ini. |

Yang menjaga angkanya tetap jujur:

- **Sampel kecil tidak memicu alarm.** Paket hilang dinilai dari batas bawah [interval Wilson][wilson], yang tetap andal
  untuk data sedikit. Satu ping hilang dari dua puluh tidak disebut gangguan.
- **Setiap target diukur pada saat yang berbeda.** Versi awal mem-ping semuanya di milidetik yang sama, sehingga satu
  gangguan sesaat tercatat di semua target. Perbandingan sebelumnya mengungkapnya, dan sudah diperbaiki.
- **Median dan P95, bukan rata-rata**, supaya satu lonjakan tidak mengaburkan keadaan umumnya.

## Riset di baliknya

NetLens berawal dari mempelajari alat yang sudah ada, dan kesalahan umum saat membaca hasil traceroute.

| Sumber | Yang dipelajari | Penerapannya di NetLens |
|---|---|---|
| [APNIC: cara membaca traceroute atau MTR][apnic] | Paket hilang di hop tengah hanya masalah bila berlanjut sampai tujuan | Setiap hop dinilai dari keadaan di belakangnya |
| [Perbandingan edisi PingPlotter][pp] | Produk yang mumpuni; edisi gratisnya untuk 1 target, riwayat 10 menit, tanpa peringatan | Banyak target, sampai 30 hari, dan notifikasi, semuanya gratis |
| [Manual PingPlotter: paket TCP][pptcp] | Pelacakan TCP di Windows perlu layanan tambahan atau Npcap | Target diukur dengan koneksi TCP biasa, tanpa memasang apa pun |
| [SmokePing: membaca grafik][smoke] | Tampilkan sebaran latensi, bukan satu garis saja | Median digambar di dalam pita terendah sampai P95 |
| [WinMTR di SourceForge][winmtr] | Tabel langsungnya berguna; halaman proyeknya terakhir diperbarui 2013 | Tabel per hop dipertahankan dan ditambah riwayat |
| [Microsoft: IcmpSendEcho2][icmp] | Satu thread bisa menangani banyak ping secara asinkron | Menjadi dasar mesin probe |
| [Team Cymru: pemetaan IP ke ASN][cymru] | Pemilik jaringan bisa dicari lewat DNS | Menampilkan perusahaan pengelola setiap hop publik |

Batas edisi diperiksa Desember 2026 dan bisa berubah. NetLens tidak berafiliasi dengan proyek-proyek ini. Nama produk
adalah milik pemiliknya masing-masing.

## Batasan

- Hanya Windows 10 versi 2004 ke atas dan Windows 11. Belum ada versi macOS atau Linux.
- Tampilannya tersedia dalam bahasa Inggris dan Indonesia. [Bahasa lain sangat diterima](CONTRIBUTING.id.md).
- Mode TCP mengukur target lewat TCP, tetapi hop di tengah tetap ditelusuri dengan ICMP.
- Belum diuji dalam pemakaian nyata: pembacaan sinyal Wi-Fi, IPv6 di luar komputer sendiri, dan notifikasi Windows.
- Untuk rentang di atas 3 jam, median dan P95 adalah perkiraan dari ringkasan per menit.
- Detail per ping disimpan 14 hari, setelah itu ringkasan per menit (bawaan 90 hari).
- Kesimpulan NetLens adalah aturan berbasis pengukuran, bukan bukti mutlak. Untuk keluhan resmi, sertakan laporannya.

## Privasi

- Tanpa akun, telemetri, atau cloud. Riwayat tetap di `%LOCALAPPDATA%\NetLens`.
- **Laporan dan riwayat memuat data jaringan Anda**: target, alamat router, nama perangkat, dan ISP. Periksa sebelum dibagikan.
- **Cek pembaruan** membaca nomor versi dari GitHub, hanya saat Anda mengekliknya. NetLens tidak pernah mengecek sendiri.
- **Tes kecepatan** bertukar data acak dengan server uji Cloudflare, hanya saat Anda mengekliknya. Seperti situs web lain,
  Cloudflare melihat alamat IP publik Anda.
- Nama perangkat dicari lewat server DNS komputer Anda, termasuk untuk alamat lokal.
- Pemilik alamat publik dicari lewat DNS Team Cymru. Fitur ini bisa dimatikan di Setelan.

## Membangun

Hanya perlu kalau Anda ingin mengubah kodenya. Perlu [Rust](https://rustup.rs) dan GCC dari WinLibs. Visual Studio tidak diperlukan.

```powershell
winget install Rustlang.Rustup BrechtSanders.WinLibs.POSIX.UCRT
```

```powershell
rustup default stable-x86_64-pc-windows-gnu
```

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

Skrip ini menjalankan semua tes, lalu menaruh hasilnya di `dist\NetLens.exe`. Skrip ini juga menyamarkan path folder
Anda, yang biasanya disimpan Rust di dalam exe, termasuk nama pengguna Windows.

## Ikut mengembangkan

NetLens bersifat open source supaya siapa pun bisa belajar darinya dan ikut menyempurnakannya. Laporan bug, terjemahan,
ide, dan kode semuanya diterima, termasuk dari pemula. Mulai dari [panduan kontribusi](CONTRIBUTING.id.md).

## Lisensi

[MIT](LICENSE). Silakan pakai, pelajari, ubah, dan bagikan.

[icmp]: https://learn.microsoft.com/en-us/windows/win32/api/icmpapi/nf-icmpapi-icmpsendecho2
[wilson]: https://en.wikipedia.org/wiki/Binomial_proportion_confidence_interval
[apnic]: https://blog.apnic.net/2022/03/28/how-to-properly-interpret-a-traceroute-or-mtr
[pp]: https://www.pingman.com/prodcomparison.php
[pptcp]: https://www.pingplotter.com/manual/tcp-packets/
[smoke]: https://oss.oetiker.ch/smokeping/doc/reading.en.html
[winmtr]: https://sourceforge.net/projects/winmtr/
[cymru]: https://www.team-cymru.com/ip-asn-mapping
