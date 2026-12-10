# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (c) ibis inc.
# Additional terms under AGPL-3.0 section 7(b): see NOTICE.
[CmdletBinding()]
param([string]$RepositoryRoot, [string]$OutputDirectory, [switch]$MeasureOnly, [switch]$Offline)
$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Join-Path $PSScriptRoot '..' }
$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $RepositoryRoot 'target/office-compat/windows' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
[void][IO.Directory]::CreateDirectory($OutputDirectory)
$utf8 = New-Object Text.UTF8Encoding($false)
$rows = New-Object 'Collections.Generic.List[string]'
$rows.Add("id`tiso`tpicture`texpected")
$wordCompat = $null
$wordDocuments = $null
$wordDocument = $null
$wordContent = $null
$wordFields = $null
function Escape-Tsv([string]$Text) { return $Text.Replace('\', '\\').Replace("`t", '\t').Replace("`r", '\r').Replace("`n", '\n') }
try {
    $wordCompat = New-Object -ComObject Word.Application
    $wordCompat.Visible = $false
    $wordCompat.DisplayAlerts = 0
    $wordCompat.AutomationSecurity = 3
    $wordDocuments = $wordCompat.Documents
    $wordDocument = $wordDocuments.Add()
    $wordContent = $wordDocument.Content
    $wordContent.LanguageID = 1033
    $wordFields = $wordDocument.Fields
    $caseLines = [IO.File]::ReadAllLines((Join-Path $RepositoryRoot 'test/compat/windows/word-date-cases.tsv'), $utf8)
    if ($caseLines.Length -lt 2 -or $caseLines[0] -ne "id`tiso`tpicture") { throw 'Invalid Word cases file.' }
    foreach ($line in $caseLines | Select-Object -Skip 1) {
        if (-not $line) { continue }
        $parts = $line.Split([char]"`t")
        if ($parts.Length -ne 3) { throw 'Invalid Word case row.' }
        $moment = [DateTime]::ParseExact($parts[1], 'yyyy-MM-ddTHH:mm:ss', [Globalization.CultureInfo]::InvariantCulture)
        $dateText = $moment.ToString('M/d/yyyy HH:mm:ss', [Globalization.CultureInfo]::InvariantCulture)
        $range = $null; $field = $null; $result = $null
        try {
            $range = $wordDocument.Range(0, 0)
            # QUOTE supplies a fixed date; a DATE field would depend on the machine clock.
            $field = $wordFields.Add($range, -1, ('QUOTE "' + $dateText + '" \@ "' + $parts[2] + '"'), $false)
            [void]$field.Update()
            $result = $field.Result
            $expected = [string]$result.Text
            if ($expected.StartsWith('Error!')) { throw "Word rejected the picture: $($parts[0]): $expected" }
            $rows.Add((@($parts[0], $parts[1], $parts[2], $expected) | ForEach-Object { Escape-Tsv $_ }) -join "`t")
            [void]$field.Delete()
        } finally {
            foreach ($owned in @($result, $field, $range)) { if ($null -ne $owned) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($owned) } }
        }
    }
    if ($rows.Count -le 1) { throw 'No Word cases were measured.' }
    [IO.File]::WriteAllLines((Join-Path $OutputDirectory 'word-dates.tsv'), $rows, $utf8)
    $metadata = [ordered]@{ measuredAtUtc = [DateTime]::UtcNow.ToString('o'); wordVersion = $wordCompat.Version; wordBuild = $wordCompat.Build; fieldLanguageId = 1033; cases = $rows.Count - 1 }
    [IO.File]::WriteAllText((Join-Path $OutputDirectory 'word-measurement.json'), ($metadata | ConvertTo-Json), $utf8)
} finally {
    if ($null -ne $wordDocument) { $wordDocument.Close(0) }
    if ($null -ne $wordCompat) { $wordCompat.Quit() }
    foreach ($owned in @($wordFields, $wordContent, $wordDocument, $wordDocuments, $wordCompat)) { if ($null -ne $owned) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($owned) } }
}
Write-Output "Measured $($rows.Count - 1) date pictures in Word for Windows. Results: $OutputDirectory"
if (-not $MeasureOnly) {
    $cargoArgs = @('run', '--locked', '--manifest-path', (Join-Path $RepositoryRoot 'tools/office-compat/Cargo.toml'), '--target-dir', (Join-Path $RepositoryRoot 'target/office-compat-build'))
    if ($Offline) { $cargoArgs += '--offline' }
    & cargo @cargoArgs -- word-dates (Join-Path $OutputDirectory 'word-dates.tsv')
    if ($LASTEXITCODE -ne 0) { throw 'Word compatibility comparison failed.' }
}
