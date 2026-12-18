# Menguji, membangun, dan menyusun folder rilis SalDisk. Tidak mengunggah apa pun.
# Jalankan: powershell -ExecutionPolicy Bypass -File .\buat-rilis.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$utf8 = New-Object Text.UTF8Encoding $false

function Test-Exit($what) { if ($LASTEXITCODE -ne 0) { throw "$what gagal" } }

# Nama folder pengguna di komputer ini tidak ikut tertulis di dalam .exe.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$config = Join-Path $env:TEMP 'saldisk-rilis.toml'
$flags = "'--remap-path-prefix=$env:USERPROFILE=~', '--remap-path-prefix=$PSScriptRoot=saldisk', '--remap-path-prefix=$cargoHome=cargo'"
[IO.File]::WriteAllText($config, "[target.x86_64-pc-windows-msvc]`nrustflags = [$flags]`n", $utf8)

$ErrorActionPreference = 'Continue'
cargo test --locked; Test-Exit 'Uji'
cargo build --release --locked --config $config; Test-Exit 'Build'
$json = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc
Test-Exit 'Membaca pustaka'
$tree = cargo tree --locked --target x86_64-pc-windows-msvc -e normal --prefix none -f '{p}'
Test-Exit 'Membaca pustaka'
$ErrorActionPreference = 'Stop'
$meta = ($json -join '') | ConvertFrom-Json
$version = ($meta.packages | Where-Object { $_.name -eq 'saldisk' }).version

$exe = Join-Path $meta.target_directory 'release\SalDisk.exe'
$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($exe))
if ($text.Contains($env:USERPROFILE)) { throw 'Nama folder pengguna masih ada di dalam .exe' }

$out = Join-Path $PSScriptRoot "rilis\v$version"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item $exe (Join-Path $out 'SalDisk.exe') -Force
Copy-Item LICENSE (Join-Path $out 'LICENSE.txt') -Force

# Lisensi semua pustaka yang ikut di dalam .exe.
$used = @{}
foreach ($l in $tree) { if ($l -match '^(\S+) v(\S+)') { $used["$($Matches[1]) $($Matches[2])"] = $true } }
$sb = New-Object Text.StringBuilder
[void]$sb.AppendLine("SalDisk $version memakai pustaka sumber terbuka berikut. Terima kasih kepada para pembuatnya.`r`n")
$bodies = [ordered]@{}
foreach ($p in ($meta.packages | Sort-Object name)) {
    if ($p.name -eq 'saldisk' -or -not $used["$($p.name) $($p.version)"]) { continue }
    [void]$sb.AppendLine("$($p.name) $($p.version) | $($p.license) | $($p.repository)")
    $dir = Split-Path $p.manifest_path
    $files = Get-ChildItem $dir -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' }
    if (-not $files) { [void]$sb.AppendLine('    (teks lisensi tidak disertakan oleh pembuatnya; lihat alamat di atas)') }
    foreach ($f in $files) {
        $body = [IO.File]::ReadAllText($f.FullName).Replace("`r`n", "`n").Trim()
        if (-not $bodies.Contains($body)) { $bodies[$body] = New-Object Collections.ArrayList }
        [void]$bodies[$body].Add("$($p.name) $($p.version)")
    }
}
foreach ($body in $bodies.Keys) {
    [void]$sb.AppendLine("`r`n" + ('=' * 78) + "`r`nBerlaku untuk: " + (($bodies[$body] | Select-Object -Unique) -join ', ') + "`r`n" + ('=' * 78) + "`r`n")
    [void]$sb.AppendLine($body.Replace("`n", "`r`n"))
}
[IO.File]::WriteAllText((Join-Path $out 'LISENSI-PIHAK-KETIGA.txt'), $sb.ToString(), $utf8)

$hash = (Get-FileHash (Join-Path $out 'SalDisk.exe') -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText((Join-Path $out 'SHA256SUMS.txt'), "$hash  SalDisk.exe`n", $utf8)
$notes = Join-Path $PSScriptRoot 'CATATAN-RILIS.md'
$body = [IO.File]::ReadAllText($notes).Replace('{VERSI}', $version).Replace('{SHA256}', $hash)
[IO.File]::WriteAllText((Join-Path $out 'CATATAN-RILIS.md'), $body, $utf8)
Remove-Item $config

# Salinan kode sumber yang siap diunggah, tanpa hasil build dan .exe.
$src = Join-Path $PSScriptRoot 'rilis\kode-sumber'
if (Test-Path $src) { Remove-Item $src -Recurse -Force }
New-Item -ItemType Directory $src | Out-Null
foreach ($n in '.cargo', '.gitignore', 'assets', 'src', 'build.rs', 'buat-rilis.ps1', 'Cargo.toml', 'Cargo.lock', 'CATATAN-RILIS.md', 'LICENSE', 'README.md') {
    if (Test-Path $n) { Copy-Item $n $src -Recurse }
}
Get-ChildItem $src -Recurse -File -Filter *.exe | Remove-Item
foreach ($f in Get-ChildItem $src -Recurse -File) {
    if ([IO.File]::ReadAllText($f.FullName).Contains($env:USERPROFILE)) { throw "Nama folder pengguna ada di $($f.Name)" }
}
"Selesai: rilis\v$version"
Get-ChildItem $out | Select-Object Name, Length
