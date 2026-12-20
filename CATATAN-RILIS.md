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

- **Apa yang bertambah?** Bandingkan dua pindaian untuk melihat folder mana yang membengkak
- **Pindah ke drive lain** untuk file besar, ke folder yang Anda pilih, dan untuk program tanpa mengubah alamatnya. Program bisa dikembalikan kapan saja
- **Pratinjau** foto, video, dan dokumen
- **Bahasa Inggris**, mengikuti bahasa Windows dan bisa diganti di Pengaturan
- **Tema gelap**, mengikuti Windows atau dipilih sendiri
- Perkenalan singkat tentang arti keempat status
- Layar pembuka dan animasi pindai baru

## Yang perlu diketahui

- File di kelompok **Aman dihapus** dihapus permanen setelah Anda setujui. File pribadi hanya dipindahkan ke Recycle Bin.
- Setelah memindahkan program, buka programnya sekali untuk memastikan semuanya berjalan. Jangan lepas drive tujuannya.
- Status "Mungkin tak terpakai" adalah dugaan. Periksa dulu sebelum menyetujuinya.
- SalDisk tidak memakai internet dan tidak mengirim data apa pun.
- Kode sumbernya terbuka dengan lisensi MIT.
