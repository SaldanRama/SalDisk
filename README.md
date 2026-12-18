# SalDisk

Aplikasi Windows untuk mencari file besar, menunjukkan mana yang aman dihapus, membersihkannya setelah disetujui, dan mengurus hal yang memperlambat komputer. Ditulis dengan Rust; satu file `.exe` tanpa instalasi dan tanpa .NET.

## Mengunduh

Ambil `SalDisk.exe` dari halaman **Releases**, simpan di folder tetap, lalu buka. Perlu Windows 10 atau 11 versi 64-bit (x64); sejauh ini baru diuji di Windows 11. Cara mencocokkan SHA-256 dan menangani peringatan SmartScreen ada di catatan tiap rilis.

## Memakai

Buka `SalDisk.exe`, pilih drive di kiri bawah, lalu tekan **Pindai** (atau F5). Pemindaian hanya membaca.

| Warna | Status | Isi | Cara hapus |
|---|---|---|---|
| Hijau | Aman dihapus | Temp, cache browser dan aplikasi, shader, sisa updater, laporan crash | Permanen |
| Oranye | Mungkin tak terpakai | Installer lama, unduhan terputus, duplikat, arsip yang sudah diekstrak | Recycle Bin |
| Biru | Periksa dulu | File pribadi 10 MB ke atas | Recycle Bin |
| Abu-abu | Dilindungi | Windows, program, dan data aplikasi | Tidak bisa dari sini |

Merah hanya dipakai untuk tindakan yang tidak bisa dibatalkan.

Peta folder memakai warna sendiri untuk jenis isi: biru folder Anda, merah muda video/foto/musik, ungu program, oranye data aplikasi, hijau aman dihapus, abu-abu tua Windows, abu-abu muda lainnya.

Keyboard: Tab berpindah tombol, panah atas/bawah memilih baris, Spasi mencentang, Esc membatalkan dialog.

Animasi mengikuti setelan Windows. Untuk mematikannya: Pengaturan, Aksesibilitas, Efek visual, Efek animasi; lalu buka ulang SalDisk.

## Performa

Halaman ini bisa dipakai tanpa memindai dulu.

| Halaman | Isi |
|---|---|
| Startup | Program dan layanan yang jalan sendiri, beserta saran mana yang aman dimatikan. Semua bisa dinyalakan lagi |
| Monitor beban | CPU, RAM, dan baca/tulis per program, diperbarui tiap dua detik. Program Windows tidak bisa ditutup dari sini |
| Copot program | Membuka uninstaller resmi, lalu menawarkan folder sisa untuk dipindahkan ke Recycle Bin |
| Kesehatan | Umur dan suhu SSD NVMe, ruang drive, RAM, baterai, dan suhu kartu grafis NVIDIA |
| Jadwal bersih | Membersihkan cache pilihan Anda tiap 7, 14, atau 30 hari lewat Task Scheduler |

- Layanan dan startup milik semua pengguna memerlukan mode administrator. Perubahan berlaku saat Windows dinyalakan lagi.
- "Terakhir dibuka" hanya tersedia untuk program yang dicatat Windows.
- Jadwal menjalankan `SalDisk.exe` dari lokasinya saat disimpan. Bila file itu dipindah, buka SalDisk sekali supaya jadwalnya ikut pindah.

## Pengaman

- Hanya lokasi cache yang dikenal yang boleh dihapus permanen. Lokasi lain tidak pernah dianggap aman.
- Tiap file diperiksa ulang tepat sebelum dihapus. File yang berubah, sedang dipakai, atau berada di balik junction dilewati.
- Cache browser dan aplikasi dilewati selama programnya berjalan.
- File pribadi hanya dipindahkan ke Recycle Bin. Salinan terakhir sebuah duplikat tidak bisa ikut terhapus sebagai duplikat.
- Startup dimatikan dengan tanda yang sama seperti Task Manager. Layanan diubah dari otomatis ke manual. Tidak ada entri yang dihapus, dan antivirus terkunci.
- Folder sisa harus bernama persis sama dengan program yang dicopot dan tidak dipakai program lain. Folder yang mungkin berisi data Anda tidak dicentang.
- Jadwal hanya menghapus kelompok Aman yang dicentang, dengan pemeriksaan ulang yang sama.
- Semua penghapusan dicatat di `%LOCALAPPDATA%\SalDisk\riwayat-hapus.txt`. Riwayat dari masa bernama SapuDisk disalin otomatis saat pertama dibuka.

Status "Mungkin tak terpakai" adalah dugaan dari jenis, umur, dan isi file. Periksa dulu sebelum menyetujuinya.

## Privasi

SalDisk tidak memakai internet, tidak punya iklan, dan tidak mengirim data apa pun. Yang disimpan di komputer Anda hanya `%LOCALAPPDATA%\SalDisk`: riwayat hapus, pengaturan jadwal, dan daftar layanan yang Anda matikan. Selengkapnya di [PRIVASI.md](PRIVASI.md).

## Menghapus SalDisk

1. Nyalakan lagi startup dan layanan yang ingin dikembalikan. Catatannya ikut hilang di langkah terakhir.
2. Matikan jadwal di halaman **Jadwal bersih**, lalu simpan.
3. Hapus `SalDisk.exe` dan folder `%LOCALAPPDATA%\SalDisk`.

## Membangun sendiri

Perlu Rust (target `x86_64-pc-windows-msvc`) dan Visual Studio Build Tools.

```powershell
cargo test
cargo build --release
```

Hasilnya di `target\release\SalDisk.exe`. Untuk menyusun folder rilis lengkap dengan SHA-256 dan lisensi pustaka, jalankan `buat-rilis.ps1`.

Untuk memeriksa aturan pada disk asli tanpa menghapus apa pun:

```powershell
cargo test --release disk_asli -- --ignored --nocapture
```

Uji `performa_asli` membaca data halaman Performa dengan cara yang sama. `jadwal_windows` membuat lalu menghapus satu tugas uji di Task Scheduler.

| Berkas | Isi |
|---|---|
| `src/rules.rs` | Aturan: lokasi mana yang aman, dilindungi, atau perlu diperiksa |
| `src/scan.rs` | Pemindai paralel dan pencari duplikat |
| `src/clean.rs` | Penghapusan beserta pemeriksaan ulangnya |
| `src/startup.rs` | Program dan layanan startup, serta sarannya |
| `src/monitor.rs` | Pengukuran beban per program |
| `src/programs.rs` | Program terpasang, uninstaller, dan folder sisa |
| `src/health.rs` | Penilaian kesehatan |
| `src/schedule.rs` | Pembersihan terjadwal |
| `src/win.rs`, `src/sys.rs` | Semua pemanggilan Windows API |
| `src/ui/` | Tampilan |
| `paket-store/` | Bahan dan panduan untuk Microsoft Store |

## Lisensi

SalDisk berlisensi [MIT](LICENSE). Lisensi pustaka yang dipakai ada di `LISENSI-PIHAK-KETIGA.txt` pada tiap rilis.
