# Installs the SongFu song engine on a Windows PC that has no SongFu (a worker): everything in one folder,
# nothing else on the PC changed. The Mac and Linux form is install.sh; SongFu's own Settings does the same on
# the computer it runs on.
#
#   irm https://songfu.app/engine/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://songfu.app/engine/install.ps1))) -Cuda -Service
#
#   -Dir DIR         where it goes (default: %USERPROFILE%\songfu-engine)
#   -Release TAG     a release's engine, such as v0.1.5 (default: the latest)
#   -Cpu, -Cuda      the PyTorch build, in place of the one picked by looking for an NVIDIA card
#   -Service         start the worker whenever you log in
#   -Manifest SRC    another manifest: an address or a file (for testing)
#
# It fetches a pinned uv and the engine's code, checks both against the manifest's checksums, and hands over to
# the engine's own setup, which fetches FFmpeg, Python, the packages and the model files.
param(
    [string]$Dir = (Join-Path $env:USERPROFILE "songfu-engine"),
    [string]$Release = "",
    [string]$Manifest = "",
    [switch]$Cpu,
    [switch]$Cuda,
    [switch]$Service
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

function Stop-With([string]$why) {
    Write-Host "songfu-engine: $why" -ForegroundColor Red
    exit 1
}

if ($Cpu -and $Cuda) { Stop-With "-Cpu and -Cuda can't both be asked for." }
if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
    Stop-With "the song engine has no build for this PC (it needs 64-bit Windows on an Intel or AMD processor)."
}
$key = "windows-x64"
if (-not $Manifest) {
    $Manifest = if ($Release) { "https://songfu.app/api/engine/$Release" } else { "https://songfu.app/api/engine/latest" }
}

$null = New-Item -ItemType Directory -Force -Path $Dir
$Dir = (Resolve-Path $Dir).Path
$down = Join-Path $Dir "downloads"
$null = New-Item -ItemType Directory -Force -Path $down

# Get-To SRC DEST: an address or a file
function Get-To([string]$src, [string]$dest) {
    if ($src -match "^https?://") {
        try { Invoke-WebRequest -Uri $src -OutFile $dest -UseBasicParsing }
        catch { Stop-With "couldn't fetch $src ($($_.Exception.Message)). Check the connection and run this again." }
    } else {
        $path = $src -replace "^file:///?", ""
        Copy-Item -LiteralPath $path -Destination $dest -Force
    }
}

# Get-Checked ITEM DEST WHAT: fetch the file the manifest names, and refuse it unless its checksum matches
function Get-Checked($item, [string]$dest, [string]$what) {
    if (-not $item -or -not $item.url -or "$($item.sha256)".Length -ne 64) {
        Stop-With "the manifest gives no address or checksum for $what."
    }
    $want = "$($item.sha256)".ToLower()
    if ((Test-Path $dest) -and ((Get-FileHash -Algorithm SHA256 -LiteralPath $dest).Hash.ToLower() -eq $want)) { return }
    $part = "$dest.part"
    Get-To $item.url $part
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $part).Hash.ToLower() -ne $want) {
        Remove-Item -LiteralPath $part -Force
        Stop-With "$what was damaged on the way (its checksum doesn't match the published one). Run this again."
    }
    Move-Item -LiteralPath $part -Destination $dest -Force
}

$kept = Join-Path $down "manifest.json"
Get-To $Manifest $kept
try { $m = Get-Content -Raw -LiteralPath $kept | ConvertFrom-Json }
catch { Stop-With "the manifest at $Manifest isn't readable." }
if ($m.manifest -ne 1) { Stop-With "the manifest at $Manifest is of a kind this script doesn't know." }
$platform = $m.platforms.$key
if (-not $platform) { Stop-With "the song engine has no build for this PC ($key)." }

Write-Host "Installing the SongFu song engine $($m.version) in $Dir"
Write-Host "  Fetching uv"
$uvZip = Join-Path $down "uv.zip"
Get-Checked $platform.uv $uvZip "uv"
$unpacked = Join-Path $down "uv-unpacked"
if (Test-Path $unpacked) { Remove-Item -Recurse -Force -LiteralPath $unpacked }
Expand-Archive -LiteralPath $uvZip -DestinationPath $unpacked -Force
$found = Get-ChildItem -LiteralPath $unpacked -Recurse -Filter "uv.exe" | Select-Object -First 1
if (-not $found) { Stop-With "the uv that was fetched has no uv program in it." }
Move-Item -LiteralPath $found.FullName -Destination (Join-Path $Dir "uv.exe") -Force
Remove-Item -Recurse -Force -LiteralPath $unpacked
Remove-Item -Force -LiteralPath $uvZip

Write-Host "  Fetching the engine"
$pack = Join-Path $down "songengine.tar.gz"
Get-Checked $m.pack $pack "the engine"
$name = "engine-$($m.version)"
$first = "$($m.build)".Trim().Split(" ")[0]
if ($first) { $name = "$name-$first" }
$engine = Join-Path $Dir $name
$new = "$engine.new"
if (Test-Path $new) { Remove-Item -Recurse -Force -LiteralPath $new }
$null = New-Item -ItemType Directory -Force -Path $new
# (tar comes with Windows 10 and later)
& tar -xzf $pack -C $new --strip-components 1
if ($LASTEXITCODE -ne 0) { Stop-With "the engine couldn't be unpacked." }
if (Test-Path $engine) { Remove-Item -Recurse -Force -LiteralPath $engine }
Move-Item -LiteralPath $new -Destination $engine
Remove-Item -Force -LiteralPath $pack

# (everything uv writes stays in the folder, and a uv of your own is neither used nor changed)
$env:UV_CACHE_DIR = Join-Path $Dir "cache"
$env:UV_PYTHON_INSTALL_DIR = Join-Path $Dir "python"
$env:UV_PYTHON_PREFERENCE = "only-managed"
$env:UV_NO_PROGRESS = "1"
foreach ($n in "VIRTUAL_ENV", "UV_PROJECT_ENVIRONMENT", "PYTHONPATH", "PYTHONHOME") {
    Remove-Item -Path "Env:$n" -ErrorAction SilentlyContinue
}
$python = if ($m.python) { "$($m.python)" } else { "3.12" }
$pass = @()
if ($Cpu) { $pass += "--cpu" }
if ($Cuda) { $pass += "--cuda" }
& (Join-Path $Dir "uv.exe") run --no-project --python $python (Join-Path $engine "src\songengine\setup.py") --root $Dir --manifest $kept @pass
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if ($Service) {
    & (Join-Path $Dir "songengine.cmd") service install
    exit $LASTEXITCODE
}
