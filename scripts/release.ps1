# Builds the zip for a GitHub release: both programs, the licences and the readme.
# Usage: powershell -ExecutionPolicy Bypass -File scripts\release.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$target = Join-Path $root 'target\dist'
$folder = Join-Path $target "BeneduceOverlay-$version-windows"
$zip = "$folder.zip"

$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rust = (rustc --print sysroot).Trim()

# Contains the C runtime, so nothing else has to be installed. Without the replacements, the programs
# would contain the folders of whoever builds them, and with them their user name.
$separator = [string][char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-Ctarget-feature=+crt-static'
    "--remap-path-prefix=$cargo=cargo"
    "--remap-path-prefix=$rust=rust"
    "--remap-path-prefix=$root=."
) -join $separator
cargo build --release --locked --target-dir $target -p overlay -p companion
if ($LASTEXITCODE -ne 0) { throw 'the build failed' }

foreach ($name in 'beneduce-overlay.exe', 'beneduce-companion.exe') {
    $bytes = [IO.File]::ReadAllBytes((Join-Path $target "release\$name"))
    $content = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
    foreach ($private in $env:USERPROFILE, $env:USERPROFILE.Replace('\', '/')) {
        if ($content.IndexOf($private, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "$name contains the folder $private"
        }
    }
}

if (Test-Path $folder) { Remove-Item $folder -Recurse }
New-Item -ItemType Directory $folder | Out-Null
foreach ($name in 'beneduce-overlay.exe', 'beneduce-companion.exe') {
    Copy-Item (Join-Path $target "release\$name") $folder
}
Copy-Item LICENSE, NOTICE.md, README.md, 'packaging\windows\Install on Windows.txt' $folder
# The pictures in the readme.
Copy-Item docs $folder -Recurse

# The licences of all libraries inside the programs.
$sources = Get-ChildItem (Join-Path $cargo 'registry\src') -Directory
$lines = cargo tree --locked -p overlay -p companion -e normal --prefix none --format '{p}|{l}'
if ($LASTEXITCODE -ne 0) { throw 'cannot list the libraries' }
$text = New-Object System.Text.StringBuilder
[void]$text.AppendLine('Libraries used by BeneduceOverlay and their licences.')
$count = 0
$apache = $null
foreach ($line in $lines -replace ' \(\*\)$' | Sort-Object -Unique) {
    # Crates of this repository have a path behind the version. They are covered by LICENSE.
    if ($line -notmatch '^(\S+) v(\S+)( \(proc-macro\))?\|(.*)$') { continue }
    $name, $release, $licence = $Matches[1], $Matches[2], $Matches[4]
    $source = $sources | ForEach-Object { Join-Path $_.FullName "$name-$release" } |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $source) { throw "the source of $name $release is missing" }
    $count++
    [void]$text.AppendLine("`r`n$('=' * 80)`r`n$name $release ($licence)`r`n$('=' * 80)")
    $files = Get-ChildItem $source -Recurse -File |
        Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|OFL|UFL)' -and $_.Length -lt 200KB }
    if (-not $files) {
        if ($licence -notmatch 'Apache-2\.0') { throw "$name $release has no licence text" }
        [void]$text.AppendLine('Used under the Apache License 2.0, printed at the end of this file.')
    }
    foreach ($file in $files) {
        $content = [IO.File]::ReadAllText($file.FullName)
        if ($file.Name -eq 'LICENSE-APACHE' -and $content -match 'END OF TERMS') { $apache = $content }
        [void]$text.AppendLine($content)
    }
}
if (-not $apache) { throw 'the text of the Apache License is missing' }
[void]$text.AppendLine("`r`n$('=' * 80)`r`nApache License 2.0`r`n$('=' * 80)`r`n$apache")
[IO.File]::WriteAllText((Join-Path $folder 'THIRD-PARTY.txt'), $text.ToString())

if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path $folder -DestinationPath $zip
$size = [math]::Round((Get-Item $zip).Length / 1MB, 1)
"$zip ($size MB, licences of $count libraries)"
"SHA-256 $((Get-FileHash $zip).Hash)"
