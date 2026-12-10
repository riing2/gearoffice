# SPDX-License-Identifier: AGPL-3.0-only
# Remove generated previews and old Debug/test builds only after verifying the newest portable bundle.
[CmdletBinding()]
param([string]$RepositoryRoot, [switch]$Apply)
$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Join-Path $PSScriptRoot '..' }
$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
$targetRoot = (Resolve-Path -LiteralPath (Join-Path $RepositoryRoot 'target')).Path
$distRoot = (Resolve-Path -LiteralPath (Join-Path $targetRoot 'dist')).Path
$check = Get-Content -LiteralPath (Join-Path $targetRoot 'gearoffice-portable-check.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$identity = [IO.File]::ReadAllText((Join-Path $RepositoryRoot 'crates/ibis-office-base/src/product.rs'))
$version = [regex]::Match($identity, 'VERSION: &str = "([^"]+)"').Groups[1].Value
$latestZip = (Resolve-Path -LiteralPath (Join-Path $distRoot "GearOffice-$version-Windows-x64.zip")).Path
if ($check.version -ne $version -or $check.zip -ne $latestZip) { throw 'Verify the newest portable bundle before cleaning old builds.' }
$expectedHash = ([IO.File]::ReadAllText("$latestZip.sha256") -split ' ')[0]
if ((Get-FileHash -LiteralPath $latestZip -Algorithm SHA256).Hash -ne $expectedHash) { throw 'The latest ZIP checksum is invalid.' }
$latestExe = (Resolve-Path -LiteralPath $check.executable).Path
if ([Diagnostics.FileVersionInfo]::GetVersionInfo($latestExe).ProductVersion -ne $version) { throw 'The latest extracted executable is invalid.' }
$keepRoot = [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName($latestExe))
if (-not $keepRoot.StartsWith($targetRoot + '\portable-smoke-', [StringComparison]::OrdinalIgnoreCase)) { throw 'Unexpected latest portable folder.' }

function Assert-GeneratedPath([string]$Path) {
    $resolved = (Resolve-Path -LiteralPath $Path).Path
    if (-not $resolved.StartsWith($targetRoot + '\', [StringComparison]::OrdinalIgnoreCase) -or $resolved -eq $distRoot -or $resolved -eq $keepRoot) { throw "Refusing cleanup outside the named generated folders: $resolved" }
    return $resolved
}
function Measure-WithoutLinks([string]$Path) {
    $root = Get-Item -LiteralPath $Path -Force
    if ($root.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing a reparse point: $Path" }
    if (-not $root.PSIsContainer) { return [long]$root.Length }
    $pending = New-Object 'Collections.Generic.Stack[IO.DirectoryInfo]'
    $pending.Push([IO.DirectoryInfo]$root)
    [long]$bytes = 0
    while ($pending.Count) {
        foreach ($entry in $pending.Pop().GetFileSystemInfos()) {
            if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing a nested reparse point: $($entry.FullName)" }
            if ($entry.Attributes -band [IO.FileAttributes]::Directory) { $pending.Push([IO.DirectoryInfo]$entry) }
            else { $bytes += ([IO.FileInfo]$entry).Length }
        }
    }
    return $bytes
}
$candidates = New-Object 'Collections.Generic.List[string]'
foreach ($name in @('debug','calc-regression','ibis-calc-core-tests','office-compat-build','office-compat-probe','gearoffice-notice-check','font-selection-tests','button-motion-tests')) {
    $path = Join-Path $targetRoot $name
    if (Test-Path -LiteralPath $path) { $candidates.Add($path) }
}
foreach ($folder in Get-ChildItem -LiteralPath $targetRoot -Directory) {
    if ($folder.Name -match '^portable-smoke-\d{8}-\d{6}$' -and $folder.FullName -ne $keepRoot) { $candidates.Add($folder.FullName) }
}
foreach ($entry in Get-ChildItem -LiteralPath $distRoot -Force) {
    if ($entry.PSIsContainer -and $entry.Name -match '^stage-\d{8}-\d{6}-\d{3}$') { $candidates.Add($entry.FullName) }
    elseif (-not $entry.PSIsContainer -and $entry.Name -match '^GearOffice-\d+\.\d+\.\d+[^\\/]*-Windows-x64[^\\/]*\.zip(?:\.sha256)?$' -and $entry.FullName -notin @($latestZip, "$latestZip.sha256")) { $candidates.Add($entry.FullName) }
}
$running = @(Get-CimInstance Win32_Process -Filter "name = 'GearOffice.exe' or name = 'ibisOffice.exe'")
$plan = @($candidates | Sort-Object -Unique | ForEach-Object {
    $path = Assert-GeneratedPath $_
    $inUse = @($running | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath -eq $path -or $_.ExecutablePath.StartsWith($path + '\', [StringComparison]::OrdinalIgnoreCase)) }).Count -gt 0
    [pscustomobject]@{path=$path; bytes=(Measure-WithoutLinks $path); inUse=$inUse}
})
if (-not $Apply) { $plan | Select-Object path,@{Name='GiB';Expression={[math]::Round($_.bytes/1GB,3)}},inUse; return }

$freeBefore = (Get-PSDrive -Name ([IO.Path]::GetPathRoot($targetRoot).TrimEnd(':\'))).Free
$preserved = New-Object 'Collections.Generic.List[string]'
$removed = New-Object 'Collections.Generic.List[string]'
foreach ($item in $plan) {
    if ($item.inUse) { continue }
    $path = Assert-GeneratedPath $item.path
    $backup = Join-Path (Join-Path $targetRoot 'preserved-user-data') ([IO.Path]::GetFileName($path))
    $rootData = Join-Path $path 'Data'
    if (Test-Path -LiteralPath $rootData -PathType Container) {
        [void][IO.Directory]::CreateDirectory($backup)
        Copy-Item -LiteralPath $rootData -Destination (Join-Path $backup 'Data') -Recurse -Force
        $preserved.Add((Join-Path $backup 'Data'))
    }
    $bundle = Join-Path $path 'GearOffice'
    if (Test-Path -LiteralPath $bundle -PathType Container) {
        # Keep portable settings, recovery files, downloaded fonts and any extra files saved beside the app.
        $packagedNames = @('GearOffice.exe','portable.flag','native-imports.txt','README.txt','build-info.json','Resources','Licenses','Source')
        foreach ($entry in Get-ChildItem -LiteralPath $bundle -Force) {
            if ($entry.Name -notin $packagedNames) {
                [void][IO.Directory]::CreateDirectory($backup)
                Copy-Item -LiteralPath $entry.FullName -Destination (Join-Path $backup $entry.Name) -Recurse -Force
                $preserved.Add((Join-Path $backup $entry.Name))
            }
        }
    }
    # Each absolute target and all its children were checked before any recursive deletion.
    Remove-Item -LiteralPath $path -Recurse -Force
    $removed.Add($path)
}
$freeAfter = (Get-PSDrive -Name ([IO.Path]::GetPathRoot($targetRoot).TrimEnd(':\'))).Free
$report = [ordered]@{version=$version; keptZip=$latestZip; keptPortable=$keepRoot; removed=$removed.ToArray(); skippedInUse=@($plan | Where-Object inUse | ForEach-Object path); preservedUserData=$preserved.ToArray(); reclaimedGiB=[math]::Round(($freeAfter-$freeBefore)/1GB,2); freeGiB=[math]::Round($freeAfter/1GB,2)}
$json = $report | ConvertTo-Json -Depth 4
$json | Set-Content -LiteralPath (Join-Path $targetRoot 'gearoffice-cleanup-report.json') -Encoding UTF8
$json
