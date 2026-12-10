<#
.SYNOPSIS
    Builds and packages a standalone Windows x64 release of GearOffice.exe.

.DESCRIPTION
    Compiles `GearOffice.exe` with maximum release optimizations (`opt-level = 3`,
    `lto = "fat"`, `codegen-units = 1`, `strip = true` from root Cargo.toml),
    embeds the Windows `.ico` and Product/Copyright metadata via `build.rs`,
    stages a clean standalone folder in `dist\GearOffice-Windows\`, and
    compresses it into `dist\GearOffice-Windows.zip` with a SHA-256 checksum.

.PARAMETER Online
    Allow Cargo to access the network (default uses `--offline --locked`).

.PARAMETER CleanCache
    Remove intermediate `target\x86_64-pc-windows-msvc` release build cache after packaging
    to keep disk usage compact.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
#>
[CmdletBinding()]
param(
    [switch]$Online,
    [switch]$CleanCache
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $RepoRoot

try {
    $Target = 'x86_64-pc-windows-msvc'
    $BinName = 'GearOffice.exe'
    $DistRoot = Join-Path $RepoRoot 'dist'
    $StageDir = Join-Path $DistRoot 'GearOffice-Windows'
    $ZipPath = Join-Path $DistRoot 'GearOffice-Windows.zip'
    $ShaPath = "$ZipPath.sha256"

    Write-Host '==> Building GearOffice (Windows x64 Release)...' -ForegroundColor Cyan

    $CargoArgs = @(
        '+1.95.0', 'build', '--release', '--locked',
        '-p', 'ibis-office-app',
        '--bin', 'GearOffice',
        '--target', $Target
    )
    if (-not $Online) {
        $CargoArgs += '--offline'
    }

    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }

    $BuiltExe = Join-Path $RepoRoot "target\$Target\release\$BinName"
    if (-not (Test-Path $BuiltExe)) {
        throw "Expected binary not found at $BuiltExe"
    }

    Write-Host '==> Staging standalone distribution folder...' -ForegroundColor Cyan
    if (Test-Path $StageDir) {
        Remove-Item $StageDir -Recurse -Force
    }
    if (Test-Path $ZipPath) {
        Remove-Item $ZipPath -Force
    }
    if (Test-Path $ShaPath) {
        Remove-Item $ShaPath -Force
    }

    New-Item -ItemType Directory -Path $StageDir -Force | Out-Null
    Copy-Item $BuiltExe (Join-Path $StageDir $BinName) -Force

    foreach ($doc in @('LICENSE', 'NOTICE')) {
        $p = Join-Path $RepoRoot $doc
        if (Test-Path $p) {
            Copy-Item $p (Join-Path $StageDir $doc) -Force
        }
    }

    Write-Host '==> Compressing dist\GearOffice-Windows.zip...' -ForegroundColor Cyan
    Compress-Archive -Path (Join-Path $StageDir '*') -DestinationPath $ZipPath -CompressionLevel Optimal

    $Hash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    "$Hash  GearOffice-Windows.zip" | Set-Content -Path $ShaPath -Encoding ASCII

    if ($CleanCache) {
        Write-Host '==> Cleaning intermediate target build cache...' -ForegroundColor Yellow
        $TargetCache = Join-Path $RepoRoot "target\$Target"
        if (Test-Path $TargetCache) {
            Remove-Item $TargetCache -Recurse -Force -ErrorAction SilentlyContinue
        }
    }

    $ExeSizeMB = [math]::Round((Get-Item (Join-Path $StageDir $BinName)).Length / 1MB, 2)
    $ZipSizeMB = [math]::Round((Get-Item $ZipPath).Length / 1MB, 2)

    Write-Host ''
    Write-Host 'Build complete!' -ForegroundColor Green
    Write-Host "  Executable : $StageDir\$BinName ($ExeSizeMB MB)"
    Write-Host "  Archive    : $ZipPath ($ZipSizeMB MB)"
    Write-Host "  SHA-256    : $Hash"
}
finally {
    Pop-Location
}
