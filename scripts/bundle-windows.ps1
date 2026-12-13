# SPDX-License-Identifier: AGPL-3.0-only
# GearOffice Windows x64 portable release, with source and dependency notices.
[CmdletBinding()]
param([string]$RepositoryRoot, [switch]$SkipBuild, [switch]$Offline)
$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Join-Path $PSScriptRoot '..' }
$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
Set-Location -LiteralPath $RepositoryRoot
$utf8 = New-Object Text.UTF8Encoding($false)
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.IO.Compression
$identity = [IO.File]::ReadAllText((Join-Path $RepositoryRoot 'crates/ibis-office-base/src/product.rs'))
$product = [regex]::Match($identity, 'NAME: &str = "([^"]+)"').Groups[1].Value
$version = [regex]::Match($identity, 'VERSION: &str = "([^"]+)"').Groups[1].Value
if ($product -notmatch '^[A-Za-z][A-Za-z0-9-]*$' -or $version -notmatch '^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$') { throw 'Invalid product identity.' }
$target = 'x86_64-pc-windows-msvc'
$buildRoot = Join-Path $RepositoryRoot 'target/windows-portable'
$exe = Join-Path $buildRoot "$target/release/gearOffice.exe"
$envNames = @('CARGO_PROFILE_RELEASE_INCREMENTAL', 'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_DEBUG', 'CARGO_ENCODED_RUSTFLAGS', 'IBIS_OFFICE_DIST')
$previous = @{}
foreach ($name in $envNames) { $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
try {
    if (-not $SkipBuild) {
        $env:CARGO_PROFILE_RELEASE_INCREMENTAL = 'false'
        $env:CARGO_PROFILE_RELEASE_LTO = 'false'
        $env:CARGO_PROFILE_RELEASE_DEBUG = '0'
        $env:IBIS_OFFICE_DIST = '1'
        $registryRoot = Join-Path $env:USERPROFILE '.cargo/registry/src'
        $rustupRoot = Join-Path $env:USERPROFILE '.rustup'
        $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$RepositoryRoot=.", "--remap-path-prefix=$registryRoot=crates.io", "--remap-path-prefix=$rustupRoot=rustup") -join [char]31
        $buildArgs = @('+1.95.0', 'build', '--release', '--locked', '-p', 'ibis-office-app', '--bin', 'gearOffice', '--target', $target, '--target-dir', $buildRoot, '--jobs', '2')
        if ($Offline) { $buildArgs += '--offline' }
        # Windows PowerShell otherwise treats Cargo's progress on stderr as a terminating error when redirected.
        $ErrorActionPreference = 'Continue'
        & cargo @buildArgs 2>&1 | ForEach-Object { Write-Output $_.ToString() }
        $cargoExit = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($cargoExit -ne 0) { throw 'Windows release build failed.' }
    }
} finally {
    foreach ($name in $envNames) { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
}
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Missing release executable: $exe" }
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
if ($info.ProductName -ne $product -or $info.ProductVersion -ne $version) { throw 'The executable does not match the requested product/version.' }
$distRoot = Join-Path $RepositoryRoot 'target/dist'
$stamp = [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss-fff')
$stageRoot = Join-Path $distRoot "stage-$stamp"
$bundleName = "$product-$version-Windows-x64"
$bundle = Join-Path $stageRoot $product
$licenses = Join-Path $bundle 'Licenses'
[void][IO.Directory]::CreateDirectory($licenses)
Copy-Item -LiteralPath $exe -Destination (Join-Path $bundle "$product.exe")
# Validate direct native dependencies when the MSVC inspection tool is present.
$vswhere = 'C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe'
if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
    $dumpbin = @(& $vswhere -latest -products '*' -find 'VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe') | Select-Object -First 1
    if ($dumpbin) {
        $nativeImports = @(& $dumpbin /dependents $exe)
        if ($LASTEXITCODE -ne 0) { throw 'Could not inspect the release executable dependencies.' }
        [IO.File]::WriteAllLines((Join-Path $bundle 'native-imports.txt'), $nativeImports, $utf8)
        if (($nativeImports -join "`n") -match '(?im)^\s*(VCRUNTIME\w*|MSVCP\w*|libgcc\S*|libstdc\S*)\.dll\s*$') { throw 'Unexpected external compiler runtime in the portable executable.' }
    }
}
[IO.File]::WriteAllText((Join-Path $bundle 'portable.flag'), "$product portable mode`n", $utf8)
foreach ($file in @('LICENSE','NOTICE','COMMERCIAL-LICENSE.md','docs/TRADEMARK.md','docs/THIRD-PARTY-NOTICES.md')) {
    Copy-Item -LiteralPath (Join-Path $RepositoryRoot $file) -Destination $licenses
}
$artborders = Join-Path $bundle 'Resources/artborders'
[void][IO.Directory]::CreateDirectory($artborders)
foreach ($file in @('OfficeOpenXML-WordprocessingMLArtBorders.zip', 'ECMA-NOTICE.txt')) {
    Copy-Item -LiteralPath (Join-Path $RepositoryRoot "crates/ibis-formats/data/artborders/$file") -Destination $artborders
}
foreach ($asset in @(
    @('crates/ibis-office-render/fonts/carlito/OFL.txt','Carlito-OFL.txt'),
    @('crates/ibis-formats/data/ECMA-NOTICE.txt','ECMA-NOTICE.txt'),
    @('crates/ibis-office-shell/icons/material/README.md','Material-Symbols.txt')
)) { Copy-Item -LiteralPath (Join-Path $RepositoryRoot $asset[0]) -Destination (Join-Path $licenses $asset[1]) }

# Resolve only the Windows application's normal dependency tree. All sources are already in Cargo's cache after building.
$treeArgs = @('+1.95.0','tree','--locked','--offline','-p','ibis-office-app','--target',$target,'-e','normal','--prefix','none','--format','{p}|{l}')
$tree = @(& cargo @treeArgs)
if ($LASTEXITCODE -ne 0) { throw 'Could not collect the Windows dependency notices.' }
$cargoDir = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$registries = @(Get-ChildItem -LiteralPath (Join-Path $cargoDir 'registry/src') -Directory)
$seen = @{}
$noticeRows = New-Object 'Collections.Generic.List[string]'
$noticeRows.Add("package`tversion`tlicense")
foreach ($line in $tree) {
    $columns = $line.Split([char]'|', 2)
    if ($columns.Length -ne 2 -or $columns[0] -notmatch '^(\S+) v([^ ]+)') { throw "Unrecognized dependency: $line" }
    $name = $Matches[1]; $packageVersion = $Matches[2]
    $local = $null
    foreach ($match in [regex]::Matches($columns[0], '\(([^)]+)\)')) {
        if ([IO.Path]::IsPathRooted($match.Groups[1].Value)) { $local = $match.Groups[1].Value }
    }
    $license = $columns[1] -replace ' \(\*\)$',''
    if (-not $license) { $license = 'See package files' }
    $key = "$name-$packageVersion"
    if ($seen.ContainsKey($key)) { continue }
    $seen[$key] = $true
    $noticeRows.Add("$name`t$packageVersion`t$license")
    if ($local -and (Test-Path -LiteralPath $local -PathType Container)) { $folder = $local }
    else {
        $folder = $null
        foreach ($registry in $registries) {
            $candidate = Join-Path $registry.FullName $key
            if (Test-Path -LiteralPath $candidate -PathType Container) { $folder = $candidate; break }
        }
    }
    if (-not $folder) { throw "Missing source for dependency notices: $key" }
    $packageLicenses = Join-Path $licenses "crates/$key"
    [void][IO.Directory]::CreateDirectory($packageLicenses)
    $licenseFiles = @(Get-ChildItem -LiteralPath $folder -Recurse -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)')
    foreach ($file in $licenseFiles) {
        $relativeNotice = $file.FullName.Substring($folder.Length).TrimStart([char[]]'\/')
        $noticeTarget = Join-Path $packageLicenses $relativeNotice
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($noticeTarget))
        Copy-Item -LiteralPath $file.FullName -Destination $noticeTarget
    }
    if ($licenseFiles.Count -eq 0 -and $name -notmatch '^ibis-|^j2k-rs$') {
        # Some crates put the notice in the README or manifest instead of a separate license file.
        foreach ($fallback in @('Cargo.toml','README.md','README','src/lib.rs')) {
            $candidate = Join-Path $folder $fallback
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { Copy-Item -LiteralPath $candidate -Destination (Join-Path $packageLicenses ([IO.Path]::GetFileName($fallback))) }
        }
    }
}
[IO.File]::WriteAllLines((Join-Path $licenses 'Windows-dependencies.tsv'), $noticeRows, $utf8)

# Include the exact working source, including initialized GPUI submodules. Never include .git, target or user documents.
$sourceFolder = Join-Path $bundle 'Source'
[void][IO.Directory]::CreateDirectory($sourceFolder)
$sourceArchive = Join-Path $sourceFolder "$product-$version-Source.zip"
$ignore = Join-Path $RepositoryRoot 'target/empty-git-ignore'
[IO.File]::WriteAllText($ignore, '', $utf8)
$gitOptions = @('-c',"core.excludesFile=$ignore",'-c','core.quotepath=false')
$tracked = @(& git @gitOptions ls-files --cached --recurse-submodules)
if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate tracked source.' }
$untracked = @(& git @gitOptions ls-files --others --exclude-standard)
if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate modified source additions.' }
# Root ls-files does not report untracked files inside initialized submodules.
$submodulePaths = @(& git config --file .gitmodules --get-regexp '^submodule\..*\.path$')
if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate source submodules.' }
foreach ($row in $submodulePaths) {
    $relativeModule = ($row -split '\s+', 2)[1]
    $moduleRoot = [IO.Path]::GetFullPath((Join-Path $RepositoryRoot $relativeModule))
    if (-not $moduleRoot.StartsWith($RepositoryRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'A submodule path escaped the repository.' }
    if (-not (Test-Path -LiteralPath (Join-Path $moduleRoot '.git'))) { continue }
    $moduleAdditions = @(& git -C $moduleRoot @gitOptions ls-files --others --exclude-standard)
    if ($LASTEXITCODE -ne 0) { throw "Could not enumerate source additions in $relativeModule." }
    foreach ($addition in $moduleAdditions) { $untracked += $relativeModule.Replace('\','/') + '/' + $addition }
}
$files = @($tracked + $untracked | Sort-Object -Unique)
$archive = [IO.Compression.ZipFile]::Open($sourceArchive, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($relative in $files) {
        if ($relative -match '^\.git(?:/|$)|^target(?:/|$)' -or [string]::IsNullOrWhiteSpace($relative)) { continue }
        $source = [IO.Path]::GetFullPath((Join-Path $RepositoryRoot $relative))
        if (-not $source.StartsWith($RepositoryRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'A source path escaped the repository.' }
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { continue }
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $source, "$product-Source/" + $relative.Replace('\','/'), [IO.Compression.CompressionLevel]::Optimal)
    }
} finally { $archive.Dispose() }
$readme = @"
$product $version - Windows 10/11 x64 portable preview

GIAI NEN TOAN BO THU MUC, sau do chay $product.exe.
Khong can cai Rust, Python, Node.js hay Microsoft Office de chay ung dung.
Cau hinh, lich su va font tuy chon duoc luu trong Data/$product cua thu muc nay.
Co the doi giao dien tai Settings > General > Appearance.
Dau tab, khoang trang va xuong doan mac dinh an; nut paragraph (Show/Hide) se hien lai.
Neu can font bo sung, Help > Setup cho phep tai font tuy chon.
Nut hinh tia sang tren thanh tieu de mo khung GearOffice AI ben phai.
Dong cuoi "Phat trien boi 2Gear" mo https://2gear.me khi bam.
Word va Excel co hieu ung tuong tac nhe; ton trong tuy chon Reduce Motion cua he thong.
Khung AI hien de soan cau hoi va chuan bi cau hinh; chua ket noi API, chua gui du lieu.
Ban preview nay chua ky so. Khong tu dong cap nhat bang ban ibisOffice goc.

Powered by ibisOffice - https://github.com/ibisjp/ibis-office
Ma nguon cua ban nay: Source/$product-$version-Source.zip
Giay phep va ghi cong: Licenses/. Xem GEAROFFICE.md trong ma nguon de build lai.
"@
[IO.File]::WriteAllText((Join-Path $bundle 'README.txt'), $readme, $utf8)
$upstream = (& git rev-parse HEAD).Trim()
$buildInfo = [ordered]@{ product=$product; version=$version; target=$target; builtAtUtc=[DateTime]::UtcNow.ToString('o'); upstreamCommit=$upstream; compiler='Rust 1.95.0'; profile='release'; staticCrt=$true; sourceFiles=$files.Count; dependencies=$seen.Count }
[IO.File]::WriteAllText((Join-Path $bundle 'build-info.json'), ($buildInfo | ConvertTo-Json), $utf8)
$temporaryZip = Join-Path $distRoot "$bundleName-$stamp.zip"
# A staging executable may be opened while packaging. Never distribute its runtime Data or unexpected files.
$archive = [IO.Compression.ZipFile]::Open($temporaryZip, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($name in @("$product.exe",'portable.flag','native-imports.txt','README.txt','build-info.json','Licenses','Resources','Source')) {
        $packagePath = Join-Path $bundle $name
        if (-not (Test-Path -LiteralPath $packagePath)) {
            if ($name -eq 'native-imports.txt') { continue }
            throw "Missing packaged resource: $packagePath"
        }
        $item = Get-Item -LiteralPath $packagePath
        $packageFiles = if ($item.PSIsContainer) { @(Get-ChildItem -LiteralPath $packagePath -Recurse -File) } else { @($item) }
        foreach ($file in $packageFiles) {
            $relative = $file.FullName.Substring($bundle.Length + 1).Replace('\','/')
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, "$product/$relative", [IO.Compression.CompressionLevel]::Optimal)
        }
    }
} finally { $archive.Dispose() }
$zip = Join-Path $distRoot "$bundleName.zip"
Move-Item -LiteralPath $temporaryZip -Destination $zip -Force
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$zip.sha256", "$hash *$([IO.Path]::GetFileName($zip))`n", $utf8)
Write-Output "Portable ZIP: $zip"
Write-Output "Staged app: $bundle"
Write-Output "SHA-256: $hash"
