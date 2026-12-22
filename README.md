# NetLens

Pemantau jaringan untuk Windows. NetLens mengukur setiap hop menuju target terus-menerus, lalu menjelaskan
dalam bahasa biasa **apakah ada masalah, di mana, sejak kapan, dan apa yang bisa dilakukan**.

## Menjalankan

Bangun dulu dengan `build.ps1` (lihat [Membangun dari kode](#membangun-dari-kode)), lalu buka `dist\NetLens.exe`. Tidak perlu instalasi, hak administrator, atau Npcap.

1. Ketik alamat di kiri atas, lalu Enter. Contoh: `google.com`, `192.168.1.10`, atau `server:443` untuk TCP.
2. Baca kotak kesimpulan di atas. Bagian jalur yang bermasalah diberi warna pada gambar jalur di bawahnya.
3. Klik kejadian di daftar paling bawah untuk melompat ke waktunya.

| Yang ingin dilakukan | Caranya |
|---|---|
| Melihat masa lalu | Geser grafik ke kanan, atau pilih rentang 5 menit sampai 30 hari |
| Memperbesar grafik | Ctrl + roda mouse di atas grafik |
| Mengirim bukti ke ISP | Simpan > Laporan untuk ISP (HTML) |
| Mengolah angka di Excel | Simpan > Data per menit (CSV) |
| Target memblokir ping | Klik tombol "Ping" di kanan atas, ganti ke TCP |

Pemantauan tetap berjalan saat jendela diperkecil, dan berhenti saat jendela ditutup.
Laporan disimpan di `Documents\NetLens`, riwayat di `%LOCALAPPDATA%\NetLens\netlens.db`.

## Cara NetLens menentukan sumber masalah

- **Loss di hop tengah tidak otomatis berarti masalah.** Banyak router membatasi balasan ping untuk dirinya sendiri.
  NetLens hanya menyalahkan sebuah hop bila gangguannya berlanjut sampai ke target.
- **Waktunya harus cocok.** Router yang selalu kehilangan sebagian balasan tidak dijadikan bukti, kecuali loss-nya
  naik bersamaan dengan loss di target.
- **Bukti harus cukup.** Satu ping hilang dari dua puluh belum disebut gangguan (batas bawah interval Wilson 95%).
- **Trafik sendiri ikut dilihat.** Bila latensi naik bersamaan dengan unduhan atau unggahan komputer ini, itu yang disebut.
- **Koneksi TCP diuji keasliannya.** Firewall, proxy, atau antivirus kadang menjawab atas nama target. NetLens
  mendeteksinya dan memberi tahu bahwa angkanya bukan dari target.

Diagnosis ini adalah aturan berbasis pengukuran, bukan kepastian. Untuk keluhan resmi, sertakan laporannya.

## Batasan

- Hanya Windows 10 versi 2004 ke atas dan Windows 11.
- Mode TCP mengukur target lewat TCP, tetapi hop di tengah tetap ditelusuri dengan ICMP.
- Grafik trafik komputer hanya direkam selama aplikasi terbuka dan disimpan 3 jam.
- Detail per ping disimpan 14 hari. Setelah itu tersisa ringkasan per menit (bawaan 90 hari, bisa diatur).
- Median dan P95 untuk rentang di atas 3 jam dihitung dari ringkasan per menit, jadi sifatnya perkiraan.

## Privasi

- **Laporan dan riwayat memuat data jaringan Anda**: alamat target, IP setiap router di jalur, nama perangkat, dan nama ISP.
  Periksa isinya sebelum dibagikan.
- Nama perangkat dicari lewat server DNS yang dipakai komputer ini, termasuk untuk alamat lokal.
- Pemilik jaringan dicari lewat DNS Team Cymru, hanya untuk IP publik. Fitur ini bisa dimatikan di Setelan.
- Selain itu, NetLens hanya menghubungi target yang Anda tambahkan dan router di jalurnya.

## Membangun dari kode

```powershell
.\build.ps1
```

Perlu Rust (target `x86_64-pc-windows-gnu`) dan GCC WinLibs. Skrip ini menjalankan semua tes, lalu menaruh hasilnya di `dist`.

| Berkas | Isi |
|---|---|
| `src/probe/icmp.rs` | Probe ICMP asinkron tanpa hak admin, satu thread untuk semua target |
| `src/probe/tcp.rs` | Pengukuran jabat tangan TCP |
| `src/engine.rs` | Penjadwal, penelusuran rute, pencatatan gangguan |
| `src/diagnose.rs`, `src/view.rs` | Mesin diagnosis dan pencocokan waktu |
| `src/stats.rs` | Statistik dan penyimpanan di memori |
| `src/store.rs` | Riwayat SQLite |
| `src/ui/` | Tampilan dan grafik |

Untuk pengujian tanpa jendela: `netlens.exe --cek 1.1.1.1 20 --data folder-uji --laporan laporan.html > hasil.txt`

## Lisensi

[MIT](LICENSE)
