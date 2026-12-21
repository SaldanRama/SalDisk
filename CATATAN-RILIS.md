# SalDisk {VERSI}

Aplikasi Windows untuk mencari file besar, menunjukkan mana yang aman dihapus, dan membersihkannya setelah Anda setujui.

## Mengunduh

Unduh **SalDisk.exe** di bawah, simpan di folder tetap (misalnya `Documents\SalDisk`), lalu buka. Tidak perlu instalasi.

Perlu Windows 10 atau 11 versi 64-bit (x64). Sejauh ini baru diuji di Windows 11.

## Bila Windows menampilkan peringatan

SalDisk belum punya tanda tangan digital, jadi SmartScreen bisa menampilkan "Windows protected your PC". Peringatan ini berarti aplikasinya belum dikenal Windows.

1. Pastikan Anda mengunduhnya dari halaman ini.
2. Cocokkan SHA-256. Buka PowerShell di folder unduhan, lalu jalankan:

   ```powershell
   Get-FileHash .\SalDisk.exe
   ```

   Hasilnya harus sama dengan:

   ```
   {SHA256}
   ```

3. Bila sama, pilih **More info**, lalu **Run anyway**. Bila berbeda, hapus file itu.

Anda tidak perlu mematikan antivirus. Bila antivirus memblokirnya, jangan dipaksa; laporkan lewat tab Issues.

## Yang berubah

- **Tombol Update**: SalDisk memeriksa GitHub saat dibuka. Bila ada versi baru, tombol **Update** muncul di menu kiri, lalu SalDisk mengunduh, memeriksa, dan membuka ulang dirinya sendiri
- Pemeriksaan otomatis bisa dimatikan di Pengaturan, dan bisa dijalankan kapan saja lewat **Periksa sekarang**
- Versi baru hanya dipakai bila SHA-256 dan nomor versinya cocok dengan rilis ini. Bila gagal, SalDisk yang lama tidak diubah

Pemakai 3.3.0 atau lebih lama perlu mengunduh versi ini sekali secara manual. Pembaruan berikutnya cukup lewat tombol Update.

## Yang perlu diketahui

- File di kelompok **Aman dihapus** dihapus permanen setelah Anda setujui. File pribadi hanya dipindahkan ke Recycle Bin.
- Setelah memindahkan program, buka programnya sekali untuk memastikan semuanya berjalan. Jangan lepas drive tujuannya.
- Status "Mungkin tak terpakai" adalah dugaan. Periksa dulu sebelum menyetujuinya.
- SalDisk hanya memakai internet untuk memeriksa dan mengunduh pembaruan dari GitHub, dan tidak mengirim data apa pun tentang komputer atau file Anda.
- Kode sumbernya terbuka dengan lisensi MIT.
