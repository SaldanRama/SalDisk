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
> - Pengatur program startup, dengan saran dan bisa dikembalikan
> - Pemantau beban CPU, RAM, dan disk
> - Pembuka uninstaller resmi dan pencari folder sisa
> - Pemeriksa kesehatan SSD, RAM, dan baterai
> - Jadwal pembersihan
>
> SalDisk tidak memakai internet dan tidak mengirim data apa pun. Kode sumbernya terbuka.

**Restricted capability: runFullTrust**

> SalDisk is a native Win32 desktop application (Rust). It needs full trust to list files across the drives the user selects, show large files and known cache locations, and delete or recycle only the items the user explicitly confirms. It runs as a normal user; elevation happens only when the user clicks "Open as administrator".

**Restricted capability: unvirtualizedResources**

> SalDisk lets the user turn startup programs off and on again, using the same per-user state that Task Manager uses (StartupApproved and the startup task state of packaged apps, both under HKCU). If HKCU writes were virtualized, the app would show the program as disabled while Windows would still start it. File system virtualization is disabled so that the deletion history in %LOCALAPPDATA%\SalDisk stays available to the user and is shared with the existing non-Store version. The app creates its own files only in that folder. Every change is made only after a user action, and startup changes can be reverted from the same page.

**Notes for certification**

> No account or network is needed. Click "Pindai" (Scan) to start; scanning is read-only. Deleting always shows a confirmation dialog first. The UI language is Indonesian. To uninstall completely: turn off the schedule on the "Jadwal bersih" page, uninstall the app, and delete %LOCALAPPDATA%\SalDisk.
