<#
.SYNOPSIS
    Runs real reproducible startup, RAM, idle CPU, and binary-size benchmarks on GearOffice.exe.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\bench-performance.ps1
#>
[CmdletBinding()]
param(
    [string]$ExePath = 'dist\GearOffice-Windows\GearOffice.exe',
    [int]$StartupRuns = 7,
    [int]$IdleWindowSeconds = 5,
    [string]$SampleFile = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$FullExe = if ([System.IO.Path]::IsPathRooted($ExePath)) { $ExePath } else { Join-Path $RepoRoot $ExePath }
if (-not (Test-Path $FullExe)) {
    throw "Executable not found: $FullExe"
}

function Get-Stats([double[]]$Values) {
    $sorted = @($Values | Sort-Object)
    $n = $sorted.Count
    if ($n -eq 0) { return $null }
    $mid = [math]::Floor($n / 2)
    $median = if ($n % 2 -eq 1) { $sorted[$mid] } else { ($sorted[$mid - 1] + $sorted[$mid]) / 2.0 }
    $p95Idx = [math]::Min($n - 1, [math]::Max(0, [math]::Ceiling($n * 0.95) - 1))
    $mean = ($sorted | Measure-Object -Average).Average
    $variance = ($sorted | ForEach-Object { [math]::Pow($_ - $mean, 2) } | Measure-Object -Average).Average
    [pscustomobject]@{
        Min    = [math]::Round($sorted[0], 1)
        Median = [math]::Round($median, 1)
        P95    = [math]::Round($sorted[$p95Idx], 1)
        Max    = [math]::Round($sorted[$n - 1], 1)
        StdDev = [math]::Round([math]::Sqrt($variance), 1)
    }
}

Write-Host '=== ENVIRONMENT ===' -ForegroundColor Cyan
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1)
$os = (Get-CimInstance Win32_OperatingSystem)
$gpu = (Get-CimInstance Win32_VideoController | Select-Object -First 1)
$ramGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
Write-Host ("OS   : {0} (Build {1})" -f $os.Caption, $os.BuildNumber)
Write-Host ("CPU  : {0} ({1}C/{2}T)" -f $cpu.Name.Trim(), $cpu.NumberOfCores, $cpu.NumberOfLogicalProcessors)
Write-Host ("RAM  : {0} GB" -f $ramGB)
Write-Host ("GPU  : {0}" -f $gpu.Name)
Write-Host ("Rust : {0}" -f (& rustc +1.95.0 --version))

Write-Host ''
Write-Host '=== BINARY SIZE & PE SECTIONS ===' -ForegroundColor Cyan
$fileInfo = Get-Item $FullExe
Write-Host ("Executable : {0}" -f $FullExe)
Write-Host ("Size       : {0:N2} MB ({1:N0} bytes)" -f ($fileInfo.Length / 1MB), $fileInfo.Length)

$bytes = [System.IO.File]::ReadAllBytes($FullExe)
$peOff = [BitConverter]::ToInt32($bytes, 0x3C)
$numSec = [BitConverter]::ToUInt16($bytes, $peOff + 6)
$optSize = [BitConverter]::ToUInt16($bytes, $peOff + 20)
$secOff = $peOff + 24 + $optSize
for ($i = 0; $i -lt $numSec; $i++) {
    $o = $secOff + ($i * 40)
    $name = [System.Text.Encoding]::ASCII.GetString($bytes, $o, 8).Trim([char]0)
    $rawSize = [BitConverter]::ToUInt32($bytes, $o + 16)
    Write-Host ("  Section {0,-8} : {1,8:N2} MB ({2:N0} bytes)" -f $name, ($rawSize / 1MB), $rawSize)
}

Write-Host ''
Write-Host ("=== STARTUP TIMING ({0} runs, --timing --quit-after-first-frame) ===" -f $StartupRuns) -ForegroundColor Cyan
$wallRuns = New-Object System.Collections.Generic.List[double]
$mainRuns = New-Object System.Collections.Generic.List[double]
$appRuns = New-Object System.Collections.Generic.List[double]
$winRuns = New-Object System.Collections.Generic.List[double]
$ffRuns = New-Object System.Collections.Generic.List[double]
$sfRuns = New-Object System.Collections.Generic.List[double]

for ($r = 1; $r -le $StartupRuns; $r++) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FullExe
    $psi.Arguments = '--timing --quit-after-first-frame'
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardOutput = $true
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $false
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $p = [System.Diagnostics.Process]::Start($psi)
    $stderr = $p.StandardError.ReadToEnd()
    $p.WaitForExit(30000) | Out-Null
    $sw.Stop()
    $wall = [math]::Round($sw.Elapsed.TotalMilliseconds, 1)
    $marks = @{}
    foreach ($line in ($stderr -split "`r?`n")) {
        if ($line -match 'GearOffice timing:\s+(\S+)\s+([0-9.]+)') {
            $marks[$Matches[1]] = [double]$Matches[2]
        }
    }
    Write-Host ("  Run {0}: wall={1}ms | main={2} | init-gpui-kit={3} | app={4} | window={5} | first-frame={6} | second-frame={7}" -f `
        $r, $wall, $marks['main'], $marks['init-gpui-kit'], $marks['app'], $marks['window'], $marks['first-frame'], $marks['second-frame'])
    $wallRuns.Add($wall)
    if ($marks.ContainsKey('main')) { $mainRuns.Add($marks['main']) }
    if ($marks.ContainsKey('app')) { $appRuns.Add($marks['app']) }
    if ($marks.ContainsKey('window')) { $winRuns.Add($marks['window']) }
    if ($marks.ContainsKey('first-frame')) { $ffRuns.Add($marks['first-frame']) }
    if ($marks.ContainsKey('second-frame')) { $sfRuns.Add($marks['second-frame']) }
}

Write-Host ''
Write-Host 'Startup Summary (All Runs):' -ForegroundColor Yellow
Write-Host ("  Wall (ms)        : {0}" -f (Get-Stats $wallRuns.ToArray()))
Write-Host ("  first-frame (ms) : {0}" -f (Get-Stats $ffRuns.ToArray()))
Write-Host ("  second-frame (ms): {0}" -f (Get-Stats $sfRuns.ToArray()))
if ($wallRuns.Count -gt 1) {
    $warmWall = $wallRuns.GetRange(1, $wallRuns.Count - 1).ToArray()
    $warmFf = if ($ffRuns.Count -gt 1) { $ffRuns.GetRange(1, $ffRuns.Count - 1).ToArray() } else { $ffRuns.ToArray() }
    Write-Host 'Startup Summary (Warm Runs 2..N):' -ForegroundColor Yellow
    Write-Host ("  Warm Wall (ms)        : {0}" -f (Get-Stats $warmWall))
    Write-Host ("  Warm first-frame (ms) : {0}" -f (Get-Stats $warmFf))
}

if ($SampleFile -and (Test-Path $SampleFile)) {
    Write-Host ''
    Write-Host ("=== DIRECT DOCUMENT OPEN ({0}) ===" -f $SampleFile) -ForegroundColor Cyan
    for ($r = 1; $r -le 3; $r++) {
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $FullExe
        $psi.Arguments = "--timing --quit-after-first-frame `"$SampleFile`""
        $psi.RedirectStandardError = $true
        $psi.RedirectStandardOutput = $true
        $psi.UseShellExecute = $false
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $p = [System.Diagnostics.Process]::Start($psi)
        $stderr = $p.StandardError.ReadToEnd()
        $p.WaitForExit(30000) | Out-Null
        $sw.Stop()
        Write-Host ("  Doc Run {0}: wall={1:N1}ms" -f $r, $sw.Elapsed.TotalMilliseconds)
        foreach ($line in ($stderr -split "`r?`n")) {
            if ($line -match 'GearOffice timing:') { Write-Host "    $line" }
        }
    }
}

Write-Host ''
Write-Host ("=== HOME SCREEN RAM & IDLE CPU ({0}s window after 3s settle) ===" -f $IdleWindowSeconds) -ForegroundColor Cyan
$proc = Start-Process -FilePath $FullExe -PassThru
try {
    Start-Sleep -Seconds 3
    $proc.Refresh()
    $ws3 = [math]::Round($proc.WorkingSet64 / 1MB, 2)
    $pm3 = [math]::Round($proc.PrivateMemorySize64 / 1MB, 2)
    $cpuStart = $proc.TotalProcessorTime.TotalMilliseconds

    Start-Sleep -Seconds $IdleWindowSeconds
    $proc.Refresh()
    $wsEnd = [math]::Round($proc.WorkingSet64 / 1MB, 2)
    $pmEnd = [math]::Round($proc.PrivateMemorySize64 / 1MB, 2)
    $cpuEnd = $proc.TotalProcessorTime.TotalMilliseconds
    $cpuDeltaMs = [math]::Round($cpuEnd - $cpuStart, 2)
    $cpuPct = [math]::Round(($cpuDeltaMs / ($IdleWindowSeconds * 1000.0)) * 100.0, 3)

    Write-Host ("  t=3s  RAM : WorkingSet = {0} MB | PrivateBytes = {1} MB" -f $ws3, $pm3)
    Write-Host ("  t={0}s RAM : WorkingSet = {1} MB | PrivateBytes = {2} MB" -f (3 + $IdleWindowSeconds), $wsEnd, $pmEnd)
    Write-Host ("  Idle CPU  : {0} ms over {1}s = {2}% (1-core equiv)" -f $cpuDeltaMs, $IdleWindowSeconds, $cpuPct)
}
finally {
    if (-not $proc.HasExited) {
        $proc.CloseMainWindow() | Out-Null
        if (-not $proc.WaitForExit(3000)) {
            $proc.Kill()
        }
    }
}
