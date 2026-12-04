# Builds SongFu for Windows (64-bit) and packs it as a release:
#   dist\windows\SongFu-<ver>\                      songfu.exe, quickrs-cli.exe, quickrs-convert.exe, LICENSE.txt (MIT),
#                                                   licences\GPL-3.0.txt and a README.txt written here
#   dist\windows\SongFu-<ver>-windows-x64.zip       that one folder at the zip's root (the updater's asset name)
#   dist\windows\SHA256SUMS.txt                     `<sha256>  <file>` for the zip, written by quickrs-cli sums
# Runs on a Windows machine with Rust (the MSVC toolchain) and LLVM for bindgen, and on the GitHub Windows runner
# (.github/workflows/release-windows.yml). It is the public build: no `brands`, no `nux`.
# The exes are not code-signed yet, so README.txt says how to get past SmartScreen.
#
# This build includes the Steinberg ASIO SDK under GPLv3, so the zip carries the GPLv3 text and README.txt links the
# source at the release tag. asio-sys fetches the SDK itself; set CPAL_ASIO_DIR to an unpacked copy to use that one.
#
#   powershell -File tools\windows\package.ps1                  version from Cargo.toml, source link at v<version>
#   powershell -File tools\windows\package.ps1 -Tag v0.2.0      the release tag the source link names
#
# For checking the script itself: -NoBuild packs the exes already in -BinDir; -OutDir writes somewhere else.
# (Kept to ASCII: Windows PowerShell 5.1 reads a script with no byte order mark as ANSI.)

param(
    [string]$Tag = '',
    [string]$OutDir = '',
    [string]$BinDir = '',
    [string]$Features = 'qrs-app/nam',
    [string]$Cargo = 'cargo',
    [switch]$NoBuild
)

$ErrorActionPreference = 'Stop'
if ($env:USERPROFILE) { $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH" }
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$target = 'x86_64-pc-windows-msvc'
$bins = @('songfu', 'quickrs-cli', 'quickrs-convert')

# the app's own version: the first `version = "..."` in Cargo.toml ([workspace.package])
$version = $null
foreach ($line in Get-Content -LiteralPath (Join-Path $root 'Cargo.toml')) {
    if ($line -match '^version = "(.+)"') { $version = $Matches[1]; break }
}
if (-not $version) { throw 'no version in Cargo.toml' }
if (-not $Tag) { $Tag = "v$version" }
if ($Tag -ne "v$version") { Write-Warning "tag $Tag but Cargo.toml says ${version}: the zip is named for $version" }

if (-not $OutDir) { $OutDir = Join-Path (Join-Path $root 'dist') 'windows' }
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
if (-not $BinDir) { $BinDir = Join-Path (Join-Path (Join-Path $root 'target') $target) 'release' }
$BinDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BinDir)
Write-Host "SongFu $version for Windows x64 (features: $Features, source at $Tag)"

if (-not $NoBuild) {
    $cargoArgs = @('build', '--release', '--target', $target, '--manifest-path', (Join-Path $root 'Cargo.toml'),
        '-p', 'qrs-app', '-p', 'qrs-cli', '-p', 'qrs-convert', '--no-default-features')
    if ($Features) { $cargoArgs += @('--features', $Features) }
    & $Cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
}
foreach ($b in $bins) {
    if (-not (Test-Path -LiteralPath (Join-Path $BinDir "$b.exe"))) { throw "no $b.exe in $BinDir" }
}

# the ASIO SDK this build used, for the read-me: its changes.txt starts "Changes in ASIO 2.3.4"
$sdkDir = $env:CPAL_ASIO_DIR
if (-not $sdkDir -and $env:TEMP) { $sdkDir = Join-Path $env:TEMP 'asio_sdk' }
$sdk = 'the current one from https://www.steinberg.net/asiosdk'
if ($sdkDir -and (Test-Path -LiteralPath (Join-Path $sdkDir 'changes.txt'))) {
    foreach ($line in Get-Content -LiteralPath (Join-Path $sdkDir 'changes.txt')) {
        if ($line -match 'Changes in ASIO\s+([0-9.]+)') { $sdk = $Matches[1]; break }
    }
}

# the folder the zip holds
$name = "SongFu-$version"
$stage = Join-Path $OutDir $name
$zip = Join-Path $OutDir "$name-windows-x64.zip"
$sums = Join-Path $OutDir 'SHA256SUMS.txt'
foreach ($old in @($stage, $zip, $sums)) {
    if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Recurse -Force }
}
New-Item -ItemType Directory -Force (Join-Path $stage 'licences') | Out-Null
foreach ($b in $bins) {
    Copy-Item -LiteralPath (Join-Path $BinDir "$b.exe") -Destination (Join-Path $stage "$b.exe")
}
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stage 'LICENSE.txt')
Copy-Item -LiteralPath (Join-Path (Join-Path $PSScriptRoot 'licences') 'GPL-3.0.txt') `
    -Destination (Join-Path (Join-Path $stage 'licences') 'GPL-3.0.txt')

# README.txt. Steinberg's rule: the first "ASIO" carries the registered sign, and the trademark line is in the credits.
$reg = [char]0xAE
$readme = @"
SongFu $version for Windows (64-bit, Windows 10 or 11)

SongFu is a practice app for learning songs from your own recordings. It
shows your part as notation or tab in time with the song, listens to you
play and scores every bar. You can loop a passage, slow it down and play
along. https://songfu.app


STARTING IT

1. Unpack the whole zip: right-click it, "Extract All...", "Extract".
   Keep the SongFu-$version folder somewhere you can write to, such as
   Documents. Avoid C:\Program Files: SongFu can't update itself there.
2. Double-click songfu.exe.
3. The first time, Windows SmartScreen says "Windows protected your PC".
   This build is not code-signed yet. Click "More info", then "Run anyway".
   This is needed once: Windows remembers it for this file.


WHAT IS IN THIS FOLDER

songfu.exe             the player
quickrs-cli.exe        command-line tools: song info, tabs, conversion,
                       sound devices
quickrs-convert.exe    converts .psarc songs to feedpaks (optional)
LICENSE.txt            the licence of SongFu's own code (MIT)
licences\GPL-3.0.txt   the licence this Windows build is distributed under
README.txt             this file


WHERE YOUR DATA IS KEPT

Settings, scores, playlists, saved licks and saved sounds are kept apart
from this folder, in

    %APPDATA%\quickRS\data

(paste that into File Explorer's address bar). Replacing this folder, by
hand or with Settings > About > Update now, leaves them alone. To remove
SongFu, delete this folder; to remove your settings and scores too, delete
the data folder.


LICENCE

SongFu's own code is MIT. This Windows build includes the Steinberg
ASIO$reg SDK under GPLv3, so this build as a whole is distributed under
GPLv3 (licences/GPL-3.0.txt).
Source: https://github.com/songfu-app/songfu/tree/$Tag

ASIO is a registered trademark of Steinberg Media Technologies GmbH.

ASIO SDK version: $sdk
SongFu is built on quickRS (MIT), https://github.com/arpan2711/quickRS-player
"@
$readme = ($readme -replace "`r`n", "`n") -replace "`n", "`r`n"
# (UTF-8 with a byte order mark, so Notepad on every Windows shows the registered sign)
[System.IO.File]::WriteAllText((Join-Path $stage 'README.txt'), "$readme`r`n", (New-Object System.Text.UTF8Encoding $true))

# exactly these files, so nothing of the builder's own (config, keys, scores) can ride along
$want = @('LICENSE.txt', 'README.txt', 'licences/GPL-3.0.txt') + ($bins | ForEach-Object { "$_.exe" }) | Sort-Object
$have = Get-ChildItem -LiteralPath $stage -Recurse -File |
    ForEach-Object { $_.FullName.Substring($stage.Length + 1).Replace('\', '/') } | Sort-Object
if (Compare-Object $want $have) { throw "the staged folder holds [$($have -join ', ')], not [$($want -join ', ')]" }

# the zip: one top folder, entry names with forward slashes (what unzip tools and the updater expect; written entry
# by entry because Compress-Archive on older Windows PowerShell writes backslashes)
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::Open($zip, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($rel in $have) {
        $src = Join-Path $stage $rel.Replace('/', [System.IO.Path]::DirectorySeparatorChar)
        [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $src, "$name/$rel", [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
    }
} finally {
    $archive.Dispose()
}

# SHA256SUMS.txt in the format the updater reads
& (Join-Path $BinDir 'quickrs-cli.exe') sums $zip -o $sums
if ($LASTEXITCODE -ne 0) { throw "quickrs-cli sums failed ($LASTEXITCODE)" }
Get-Content -LiteralPath $sums | Write-Host
Write-Host "built $zip"
