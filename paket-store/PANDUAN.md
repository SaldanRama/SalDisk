# Menerbitkan SalDisk di Microsoft Store

Aplikasi dari Store ditandatangani oleh Microsoft, jadi pengguna tidak melihat peringatan SmartScreen. Peringatan tetap bisa muncul untuk `SalDisk.exe` yang diunduh dari GitHub.

## Sekali saja

1. Buka https://storedeveloper.microsoft.com, pilih **Get started for free**, lalu **Individual developer**. Siapkan kartu identitas dan kamera untuk verifikasi.
2. Di Partner Center, buka **Apps & games > New product > MSIX or PWA app**, lalu pesan nama **SalDisk**.
3. Buka **Product identity** dan salin tiga nilainya ke `paket-store/identitas.json`:

   | Di Partner Center | Di identitas.json |
   |---|---|
   | Package/Identity/Name | `name` |
   | Package/Identity/Publisher | `publisher` |
   | Package/Properties/PublisherDisplayName | `publisherDisplayName` |

## Tiap versi

1. Naikkan `version` di `Cargo.toml` dan perbarui `CATATAN-RILIS.md`.
2. Jalankan `buat-rilis.ps1`, lalu `buat-paket-store.ps1`.
3. Unggah `rilis/store/SalDisk-<versi>.msix` di Partner Center. Tanda tangan tidak perlu; Microsoft yang melakukannya.

## Isian pengajuan

- **Category:** Utilities & tools
- **Price:** Free
- **Privacy policy URL:** https://github.com/SaldanRama/SalDisk/blob/main/PRIVASI.md
- **Support contact:** https://github.com/SaldanRama/SalDisk/issues

- **Screenshots dan ikon:** `rilis/store/gambar` (tidak ikut di repositori)

**Description**

> SalDisk mencari file besar di komputer Anda dan menjelaskan mana yang aman dihapus, mana yang perlu diperiksa dulu, dan mana yang harus dibiarkan.
>
> Tidak ada yang dihapus tanpa persetujuan Anda. File pribadi hanya dipindahkan ke Recycle Bin, dan setiap penghapusan tercatat di riwayat.
>
> - Peta folder berwarna menurut jenis isi
> - Pembersih file sementara dan cache yang dikenal
> - Perbandingan antarpindaian: folder mana yang bertambah besar
> - Pratinjau foto, video, dan dokumen
> - Pemindah file besar dan program ke drive lain, yang bisa dikembalikan
> - Pengatur program startup, dengan saran dan bisa dikembalikan
> - Pemantau beban CPU, RAM, dan disk
> - Pembuka uninstaller resmi dan pencari folder sisa
> - Pemeriksa kesehatan SSD, RAM, dan baterai
> - Jadwal pembersihan
>
> Tersedia dalam bahasa Indonesia dan Inggris, dengan tema terang dan gelap. SalDisk tidak memakai internet dan tidak mengirim data apa pun. Kode sumbernya terbuka.

Untuk listing **English (United States)**:

> SalDisk finds the large files on your PC and explains which are safe to delete, which to review first, and which to leave alone.
>
> Nothing is deleted without your approval. Personal files only go to the Recycle Bin, and every deletion is logged.
>
> - Folder map colored by type of content
> - Cleaner for temporary files and known caches
> - Scan-to-scan comparison that shows which folders grew
> - Previews for photos, videos and documents
> - Moves large files and programs to another drive, and can move programs back
> - Startup manager with advice, fully reversible
> - CPU, RAM and disk load monitor
> - Opens official uninstallers and finds leftover folders
> - Health check for SSD, RAM and battery
> - Scheduled cleanup
>
> Available in English and Indonesian, with light and dark themes. SalDisk never uses the internet and sends no data. Its source code is open.

Tiap alasan izin khusus maksimal sekitar 500 karakter.

**Restricted capability: runFullTrust**

> SalDisk is a native Win32 desktop application (Rust). It needs full trust to list files across the drives the user selects, show large files and known cache locations, and delete or recycle only the items the user explicitly confirms. It runs as a normal user; elevation happens only when the user chooses to reopen it as administrator. Moving a program copies its folder to another drive and leaves a folder junction, only after confirmation, and can be undone.

**Restricted capability: unvirtualizedResources**

> SalDisk lets the user turn startup programs off and on, using the same HKCU state as Task Manager (StartupApproved and packaged startup tasks). If HKCU writes were virtualized, the app would show a program as disabled while Windows still starts it. File virtualization is off so the deletion history in %LOCALAPPDATA%\SalDisk is shared with the non-Store version. Changes happen only after a user action and startup changes can be reverted on the same page.

**Notes for certification**

> No account or network is needed. Click "Scan" to start; scanning is read-only. Deleting and moving always show a confirmation dialog first. The UI follows the Windows language (English or Indonesian) and can be changed in Settings (gear icon). To uninstall completely: move back any program you moved, turn off the schedule on the "Cleanup schedule" page, uninstall the app, and delete %LOCALAPPDATA%\SalDisk.
