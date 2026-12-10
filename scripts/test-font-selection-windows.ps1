# SPDX-License-Identifier: AGPL-3.0-only
[CmdletBinding()]
param([string]$RepositoryRoot)
$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Join-Path $PSScriptRoot '..' }
$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
Set-Location -LiteralPath $RepositoryRoot
$testRoot = Join-Path $RepositoryRoot 'target/font-selection-tests'
[void][IO.Directory]::CreateDirectory($testRoot)
$artifactLog = Join-Path $testRoot 'model-artifacts.jsonl'
$ErrorActionPreference = 'Continue'
& cargo +1.95.0 build --locked --offline -p ibis-doc-model --message-format=json 2> (Join-Path $testRoot 'model-build.log') | ForEach-Object { $_.ToString() } | Set-Content -LiteralPath $artifactLog -Encoding UTF8
$buildExit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($buildExit -ne 0) { throw 'Could not build the document model for the regression test.' }
$artifacts = @(Get-Content -LiteralPath $artifactLog -Encoding UTF8 | ForEach-Object { $_ | ConvertFrom-Json })
$model = $artifacts | Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'ibis_doc_model' } | Select-Object -Last 1
$rlib = $model.filenames | Where-Object { $_ -like '*.rlib' } | Select-Object -First 1
if (-not $rlib) { throw 'The document-model library artifact was not found.' }
$binary = Join-Path $testRoot 'font-selection-tests.exe'
$libraryRoot = [IO.Path]::GetDirectoryName($rlib)
$dependencyRoot = if ([IO.Path]::GetFileName($libraryRoot) -eq 'deps') { $libraryRoot } else { Join-Path $libraryRoot 'deps' }
$testArgs = @('+1.95.0','--edition=2024','--crate-name','gearoffice_font_selection_tests','--test',(Join-Path $RepositoryRoot 'tools/font-selection-tests.rs'),'--extern',"ibis_doc_model=$rlib",'-L',"dependency=$dependencyRoot",'-o',$binary)
foreach ($search in @($artifacts | Where-Object { $_.reason -eq 'build-script-executed' } | ForEach-Object { $_.linked_paths } | Sort-Object -Unique)) {
    if ($search) { $testArgs += @('-L', $search) }
}
& rustc @testArgs
if ($LASTEXITCODE -ne 0) { throw 'Could not compile the font-selection regression tests.' }
& $binary
if ($LASTEXITCODE -ne 0) { throw 'Font-selection regression tests failed.' }
