# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (c) ibis inc.
# Additional terms under AGPL-3.0 section 7(b): see NOTICE.
[CmdletBinding()]
param(
    [string]$RepositoryRoot,
    [string]$OutputDirectory,
    [switch]$MeasureOnly,
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Join-Path $PSScriptRoot '..' }
$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $RepositoryRoot 'target/office-compat/windows' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
[void][IO.Directory]::CreateDirectory($OutputDirectory)
$caseDirectory = Join-Path $RepositoryRoot 'test/compat/windows'
$utf8 = New-Object Text.UTF8Encoding($false)
$invariant = [Globalization.CultureInfo]::InvariantCulture

function Escape-Tsv([string]$Text) {
    return $Text.Replace('\', '\\').Replace("`t", '\t').Replace("`r", '\r').Replace("`n", '\n')
}
function Write-Tsv([string]$Name, [Collections.Generic.List[string]]$Lines) {
    [IO.File]::WriteAllLines((Join-Path $OutputDirectory $Name), $Lines, $utf8)
}
function Read-Cases([string]$Name, [string[]]$Columns) {
    # These are literal TSV fields. CSV quoting would change a format starting with a quote.
    $lines = [IO.File]::ReadAllLines((Join-Path $caseDirectory $Name), $utf8)
    if ($lines.Length -lt 2 -or $lines[0] -ne ($Columns -join "`t")) { throw "Invalid case file: $Name" }
    foreach ($line in $lines | Select-Object -Skip 1) {
        if ($line.Length -eq 0) { continue }
        $fields = $line.Split([char]"`t")
        if ($fields.Length -ne $Columns.Length) { throw "Invalid TSV row in $Name" }
        $row = [ordered]@{}
        for ($column = 0; $column -lt $Columns.Length; $column++) { $row[$Columns[$column]] = $fields[$column] }
        [pscustomobject]$row
    }
}

$excelCompat = $null
$compatWorkbooks = $null
$compatWorkbook = $null
$compatWorksheets = $null
$compatSheet = $null
$compatCell = $null
$compatColumn = $null
try {
    # Create our own Excel instance; never attach to or close the user's workbooks.
    $excelCompat = New-Object -ComObject Excel.Application
    $excelCompat.Visible = $false
    $excelCompat.DisplayAlerts = $false
    $excelCompat.EnableEvents = $false
    $excelCompat.AutomationSecurity = 3
    $compatWorkbooks = $excelCompat.Workbooks
    $compatWorkbook = $compatWorkbooks.Add()
    $compatWorksheets = $compatWorkbook.Worksheets
    $compatSheet = $compatWorksheets.Item(1)
    $compatCell = $compatSheet.Range('A1')
    $compatColumn = $compatCell.EntireColumn
    $compatColumn.ColumnWidth = 100

    $numberRows = New-Object 'Collections.Generic.List[string]'
    $numberRows.Add("id`tcode`tvalue`tkind`tdate1904`texpected")
    $numberCases = @(Read-Cases 'numfmt-cases.tsv' @('id', 'code', 'value', 'kind', 'date1904'))
    if ($numberCases.Count -eq 0) { throw 'No number format cases were found.' }
    foreach ($case in $numberCases) {
        if ($case.date1904 -notin @('0', '1')) { throw "Invalid date system: $($case.id)" }
        $compatWorkbook.Date1904 = $case.date1904 -eq '1'
        [void]$compatCell.Clear()
        $compatCell.NumberFormat = '@'
        switch ($case.kind) {
            'n' { $compatCell.Value2 = [double]::Parse($case.value, $invariant) }
            't' { $compatCell.Value2 = [string]$case.value }
            'b' { $compatCell.Value2 = $case.value -eq 'TRUE' }
            default { throw "Invalid input kind: $($case.kind)" }
        }
        $compatCell.NumberFormat = [string]$case.code
        $numberRows.Add((@($case.id, $case.code, $case.value, $case.kind, $case.date1904, [string]$compatCell.Text) | ForEach-Object { Escape-Tsv $_ }) -join "`t")
    }
    Write-Tsv 'excel-numfmt.tsv' $numberRows

    $formulaRows = New-Object 'Collections.Generic.List[string]'
    $formulaRows.Add("id`tformula`tkind`tdate1904`texpected")
    $formulaCases = @(Read-Cases 'formula-cases.tsv' @('id', 'formula', 'date1904'))
    if ($formulaCases.Count -eq 0) { throw 'No formula cases were found.' }
    foreach ($case in $formulaCases) {
        if ($case.date1904 -notin @('0', '1')) { throw "Invalid date system: $($case.id)" }
        $compatWorkbook.Date1904 = $case.date1904 -eq '1'
        [void]$compatCell.Clear()
        $compatCell.NumberFormat = 'General'
        $compatCell.Formula2 = '=' + $case.formula
        [void]$excelCompat.CalculateFull()
        $result = $compatCell.Value2
        if ($compatSheet.Evaluate('ISERROR(A1)')) { $kind = 'e'; $expected = [string]$compatCell.Text }
        elseif ($result -is [bool]) { $kind = 'b'; $expected = $result.ToString().ToUpperInvariant() }
        elseif ($result -is [string]) { $kind = 't'; $expected = $result }
        elseif ($null -ne $result) { $kind = 'n'; $expected = ([double]$result).ToString('R', $invariant) }
        else { throw "Formula produced no value: $($case.id)" }
        $formulaRows.Add((@($case.id, $case.formula, $kind, $case.date1904, $expected) | ForEach-Object { Escape-Tsv $_ }) -join "`t")
    }
    Write-Tsv 'excel-formulas.tsv' $formulaRows
    $metadata = [ordered]@{
        measuredAtUtc = [DateTime]::UtcNow.ToString('o')
        excelVersion = $excelCompat.Version
        excelBuild = $excelCompat.Build
        operatingSystem = $excelCompat.OperatingSystem
        countrySetting = $excelCompat.International(2)
        decimalSeparator = $excelCompat.International(3)
        dateOrder = $excelCompat.International(32)
        numberFormatCases = $numberCases.Count
        formulaCases = $formulaCases.Count
    }
    [IO.File]::WriteAllText((Join-Path $OutputDirectory 'measurement.json'), ($metadata | ConvertTo-Json), $utf8)
} finally {
    if ($null -ne $compatWorkbook) { $compatWorkbook.Close($false) }
    if ($null -ne $excelCompat) { $excelCompat.Quit() }
    foreach ($owned in @($compatColumn, $compatCell, $compatSheet, $compatWorksheets, $compatWorkbook, $compatWorkbooks, $excelCompat)) {
        if ($null -ne $owned -and [Runtime.InteropServices.Marshal]::IsComObject($owned)) {
            [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($owned)
        }
    }
}

Write-Output "Measured $($numberCases.Count) number formats and $($formulaCases.Count) formulas in Excel for Windows."
Write-Output "Results: $OutputDirectory"
if (-not $MeasureOnly) {
    $cargoArgs = @('run', '--locked', '--manifest-path', (Join-Path $RepositoryRoot 'tools/office-compat/Cargo.toml'), '--target-dir', (Join-Path $RepositoryRoot 'target/office-compat-build'))
    if ($Offline) { $cargoArgs += '--offline' }
    $failed = $false
    foreach ($mode in @('numfmt', 'formulas')) {
        & cargo @cargoArgs -- $mode (Join-Path $OutputDirectory "excel-$mode.tsv")
        if ($LASTEXITCODE -ne 0) { $failed = $true }
    }
    if ($failed) { throw 'Excel compatibility comparison failed; see the differences above.' }
}
