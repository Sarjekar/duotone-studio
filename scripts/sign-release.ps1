<#
.SYNOPSIS
    Signs Duotone Studio release binaries with SHA-256 Authenticode and an RFC 3161 timestamp.
.DESCRIPTION
    Does NOT generate or embed fake certificates. Supply either a hardware/OV/EV certificate
    PFX path or thumbprint via parameters or environment variables:
      - DUOTONE_SIGN_PFX / DUOTONE_SIGN_PASSWORD
      - DUOTONE_SIGN_THUMBPRINT
      - DUOTONE_TIMESTAMP_URL (default: http://timestamp.digicert.com)
#>
param(
    [string]$DistDir = (Join-Path (Join-Path $PSScriptRoot "..") "dist\duotone-v1.1.0-windows-x64"),
    [string]$PfxPath = $env:DUOTONE_SIGN_PFX,
    [string]$PfxPassword = $env:DUOTONE_SIGN_PASSWORD,
    [string]$Thumbprint = $env:DUOTONE_SIGN_THUMBPRINT,
    [string]$TimestampUrl = $(if ($env:DUOTONE_TIMESTAMP_URL) { $env:DUOTONE_TIMESTAMP_URL } else { "http://timestamp.digicert.com" })
)

$ErrorActionPreference = "Stop"

$signtool = (Get-Command signtool.exe -ErrorAction SilentlyContinue).Source
if (-not $signtool) {
    throw "signtool.exe not found. Install the Windows 10/11 SDK or run inside a Developer PowerShell."
}

$targets = @(
    (Join-Path $DistDir "duotone.exe"),
    (Join-Path $DistDir "duotone-cli.exe")
)

foreach ($exe in $targets) {
    if (-not (Test-Path $exe)) {
        throw "Executable not found: $exe"
    }
    if (-not [string]::IsNullOrWhiteSpace($Thumbprint)) {
        & $signtool sign /sha1 $Thumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 /d "Duotone Studio" /du "https://github.com/Sarjekar/duotone-studio" $exe
    } elseif (-not [string]::IsNullOrWhiteSpace($PfxPath)) {
        $argsList = @("sign", "/f", $PfxPath, "/fd", "SHA256", "/tr", $TimestampUrl, "/td", "SHA256", "/d", "Duotone Studio", "/du", "https://github.com/Sarjekar/duotone-studio")
        if (-not [string]::IsNullOrWhiteSpace($PfxPassword)) {
            $argsList += @("/p", $PfxPassword)
        }
        $argsList += $exe
        & $signtool @argsList
    } else {
        throw "No signing identity provided. Set -Thumbprint / DUOTONE_SIGN_THUMBPRINT or -PfxPath / DUOTONE_SIGN_PFX."
    }
    if ($LASTEXITCODE -ne 0) {
        throw "signtool failed for $exe (exit code $LASTEXITCODE)"
    }
    & $signtool verify /pa /all $exe
    if ($LASTEXITCODE -ne 0) {
        throw "Authenticode verification failed for $exe"
    }
}

# Refresh SHA256SUMS.txt after signing.
$hashLines = @()
Get-ChildItem $DistDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name | ForEach-Object {
    $h = (Get-FileHash -Algorithm SHA256 $_.FullName).Hash.ToLowerInvariant()
    $hashLines += "$h  $($_.Name)"
}
Set-Content -Path (Join-Path $DistDir "SHA256SUMS.txt") -Value $hashLines -Encoding ascii
Write-Host "Signed and verified release executables successfully." -ForegroundColor Green
