<#
.SYNOPSIS
    Builds portable zero-dependency Duotone Studio v1.1.0 Windows x64 release binaries
    strictly offline with full path-prefix remapping, standalone executables, zip archive,
    and unified SHA-256 checksums.
.DESCRIPTION
    Supports both installed `x86_64-pc-windows-gnullvm` (using self-contained `rust-lld.exe`)
    and `x86_64-pc-windows-msvc` (with static CRT `-C target-feature=+crt-static`).
#>
param(
    [string]$Target = "",
    [switch]$SkipCopyReadme
)

$ErrorActionPreference = "Stop"
$Version = "1.1.0"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RepoRoot

if ([string]::IsNullOrWhiteSpace($Target)) {
    $hostLine = (rustc -vV | Where-Object { $_ -like "host:*" }) | Select-Object -First 1
    $Target = ($hostLine -replace "^host:\s*", "").Trim()
}

Write-Host "Building Duotone Studio v$Version (offline release) for target: $Target" -ForegroundColor Cyan

$sysroot = (rustc --print sysroot).Trim()
$userProfile = $env:USERPROFILE
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $userProfile ".cargo" }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $userProfile ".rustup" }

# Strip all local filesystem paths from compiled binary bytes (ASCII & panic metadata).
$flags = @(
    "--remap-path-prefix=$RepoRoot=/src",
    "--remap-path-prefix=$sysroot=/rust",
    "--remap-path-prefix=$cargoHome=/cargo",
    "--remap-path-prefix=$rustupHome=/rustup",
    "--remap-path-prefix=$userProfile=/user"
)

if ($Target -like "*gnullvm*") {
    $lld = Join-Path $sysroot "lib\rustlib\$Target\bin\rust-lld.exe"
    if (Test-Path $lld) {
        $flags += "-C"
        $flags += "linker=$lld"
        $flags += "-C"
        $flags += "link-self-contained=yes"
    }
} elseif ($Target -like "*msvc*") {
    $flags += "-C"
    $flags += "target-feature=+crt-static"
}

$env:RUSTFLAGS = ($flags -join " ")
$hostLine = (rustc -vV | Where-Object { $_ -like "host:*" }) | Select-Object -First 1
$hostTriple = ($hostLine -replace "^host:\s*", "").Trim()
if ($Target -eq $hostTriple) {
    Write-Host "Running: cargo build --offline --release --workspace"
    cargo build --offline --release --workspace
    $BinDir = Join-Path $RepoRoot "target\release"
} else {
    Write-Host "Running: cargo build --offline --release --workspace --target $Target"
    cargo build --offline --release --workspace --target $Target
    $BinDir = Join-Path $RepoRoot "target\$Target\release"
}
if ($LASTEXITCODE -ne 0) {
    throw "Release build failed with exit code $LASTEXITCODE"
}

$DistRoot = Join-Path $RepoRoot "dist"
$DistDir = Join-Path $DistRoot "duotone-v$Version-windows-x64"
$ZipPath = Join-Path $DistRoot "duotone-v$Version-windows-x64.zip"
if (Test-Path $DistDir) {
    Remove-Item $DistDir -Recurse -Force
}
New-Item -ItemType Directory -Force $DistDir | Out-Null

Copy-Item (Join-Path $BinDir "duotone.exe") $DistDir -Force
Copy-Item (Join-Path $BinDir "duotone-cli.exe") $DistDir -Force
Copy-Item (Join-Path $RepoRoot "LICENSE") $DistDir -Force
if (-not $SkipCopyReadme -and (Test-Path (Join-Path $RepoRoot "README.md"))) {
    Copy-Item (Join-Path $RepoRoot "README.md") $DistDir -Force
}

if (Test-Path $ZipPath) {
    Remove-Item $ZipPath -Force
}
Compress-Archive -Path "$DistDir\*" -DestinationPath $ZipPath -Force

# Unified SHA256SUMS.txt covering both standalone .exe binaries, bundle zip, README, and LICENSE.
$hashLines = @()
Get-ChildItem $DistDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name | ForEach-Object {
    $h = (Get-FileHash -Algorithm SHA256 $_.FullName).Hash.ToLowerInvariant()
    $hashLines += "$h  $($_.Name)"
}
$zipHash = (Get-FileHash -Algorithm SHA256 $ZipPath).Hash.ToLowerInvariant()
$hashLines += "$zipHash  $(Split-Path $ZipPath -Leaf)"
Set-Content -Path (Join-Path $DistRoot "SHA256SUMS.txt") -Value $hashLines -Encoding ascii
Copy-Item (Join-Path $DistRoot "SHA256SUMS.txt") (Join-Path $DistDir "SHA256SUMS.txt") -Force

Write-Host "`nPackaged release artifacts in: $DistDir" -ForegroundColor Green
Get-ChildItem $DistDir | Format-Table Name, Length
Get-Item $ZipPath, (Join-Path $DistRoot "SHA256SUMS.txt") | Format-Table Name, Length
