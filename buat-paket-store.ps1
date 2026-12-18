# Menyusun paket MSIX untuk Microsoft Store dari rilis terakhir. Tidak mengunggah apa pun.
# Jalankan buat-rilis.ps1 lebih dulu. Isi paket-store\identitas.json dari Partner Center > Product identity.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$utf8 = New-Object Text.UTF8Encoding $false
$version = [regex]::Match([IO.File]::ReadAllText("$PSScriptRoot\Cargo.toml"), '(?m)^version = "([\d.]+)"').Groups[1].Value
$exe = "$PSScriptRoot\rilis\v$version\SalDisk.exe"
if (-not (Test-Path $exe)) { throw "Jalankan buat-rilis.ps1 dulu; rilis v$version belum ada" }
$id = [IO.File]::ReadAllText("$PSScriptRoot\paket-store\identitas.json") | ConvertFrom-Json
$test = $id.publisher -eq 'CN=SalDisk-Uji'

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $kit) { throw 'Windows SDK belum terpasang' }
$kit = $kit.DirectoryName

# Disusun di folder sementara, karena alat Windows SDK menolak path yang panjang.
$work = Join-Path $env:TEMP 'saldisk-store'
$dir = "$work\isi"
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force $dir, "$PSScriptRoot\rilis\store" | Out-Null
Copy-Item $exe $dir
Copy-Item paket-store\Assets $dir -Recurse
Copy-Item LICENSE "$dir\LICENSE.txt"
Copy-Item "rilis\v$version\LISENSI-PIHAK-KETIGA.txt" $dir
$xml = [IO.File]::ReadAllText("$PSScriptRoot\paket-store\AppxManifest.xml")
$safe = { param($s) [Security.SecurityElement]::Escape($s) }
$xml = $xml.Replace('{NAME}', (& $safe $id.name)).Replace('{PUBLISHER}', (& $safe $id.publisher)).Replace('{PUBLISHER_NAME}', (& $safe $id.publisherDisplayName)).Replace('{VERSION}', $version)
[IO.File]::WriteAllText("$dir\AppxManifest.xml", $xml, $utf8)

$config = "$work\priconfig.xml"
$name = "SalDisk-$version$(if ($test) { '-uji' }).msix"
$out = "$work\$name"
$ErrorActionPreference = 'Continue'
& "$kit\makepri.exe" createconfig /cf $config /dq id-ID /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE) { throw 'makepri createconfig gagal' }
# Satu indeks untuk semua ukuran ikon.
$pri = [IO.File]::ReadAllText($config)
[IO.File]::WriteAllText($config, ($pri -replace '(?s)<packaging>.*?</packaging>', ''), $utf8)
& "$kit\makepri.exe" new /pr $dir /cf $config /mn "$dir\AppxManifest.xml" /of "$dir\resources.pri" /o | Out-Null
if ($LASTEXITCODE) { throw 'makepri new gagal' }
& "$kit\makeappx.exe" pack /d $dir /p $out /o
if ($LASTEXITCODE) { throw 'makeappx gagal' }
Move-Item $out "$PSScriptRoot\rilis\store\$name" -Force
Remove-Item $work -Recurse -Force
if ($test) { 'Identitas masih contoh, jadi paket ini hanya untuk uji. Isi paket-store\identitas.json sebelum mengunggah ke Store.' }
Get-Item "$PSScriptRoot\rilis\store\$name" | Select-Object Name, Length
