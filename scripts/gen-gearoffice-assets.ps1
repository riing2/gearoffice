# SPDX-License-Identifier: AGPL-3.0-only
# GearOffice brand assets, generated as original vector geometry and outlined text.
[CmdletBinding()]
param([string]$RepositoryRoot)
$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Join-Path $PSScriptRoot '..' }
$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
Add-Type -AssemblyName System.Drawing
$invariant = [Globalization.CultureInfo]::InvariantCulture
$utf8 = New-Object Text.UTF8Encoding($false)
$logoDirectory = Join-Path $RepositoryRoot 'crates/ibis-office-shell/logo'
$iconPath = Join-Path $RepositoryRoot 'crates/ibis-office-app/windows/GearOffice.ico'
function Number([double]$Value) { return $Value.ToString('0.###', $invariant) }
function Gear-Points([double]$Scale) {
    $radii = @(15.5, 19, 19, 15.5)
    for ($index = 0; $index -lt 32; $index++) {
        $angle = ($index * 2 * [math]::PI / 32) - [math]::PI / 2
        $radius = $radii[$index % 4]
        New-Object Drawing.PointF([single]((20 + [math]::Cos($angle) * $radius) * $Scale), [single]((20 + [math]::Sin($angle) * $radius) * $Scale))
    }
}
$points = @(Gear-Points 1)
$polygon = ($points | ForEach-Object { (Number $_.X) + ',' + (Number $_.Y) }) -join ' '
$path = New-Object Drawing.Drawing2D.GraphicsPath
$family = New-Object Drawing.FontFamily('Segoe UI')
try {
    $path.AddString('GearOffice', $family, [int][Drawing.FontStyle]::Bold, 26, (New-Object Drawing.PointF(43, 3)), [Drawing.StringFormat]::GenericTypographic)
    $svgPath = New-Object Text.StringBuilder
    $p = $path.PathPoints; $types = $path.PathTypes
    for ($index = 0; $index -lt $p.Length; $index++) {
        $type = $types[$index] -band 7
        if ($type -eq 0) { [void]$svgPath.Append('M' + (Number $p[$index].X) + ' ' + (Number $p[$index].Y)) }
        elseif ($type -eq 1) { [void]$svgPath.Append('L' + (Number $p[$index].X) + ' ' + (Number $p[$index].Y)) }
        elseif ($type -eq 3) {
            [void]$svgPath.Append('C' + (Number $p[$index].X) + ' ' + (Number $p[$index].Y) + ' ' + (Number $p[$index+1].X) + ' ' + (Number $p[$index+1].Y) + ' ' + (Number $p[$index+2].X) + ' ' + (Number $p[$index+2].Y))
            $index += 2
        }
        if (($types[$index] -band 128) -ne 0) { [void]$svgPath.Append('Z') }
    }
    $svg = '<svg xmlns="http://www.w3.org/2000/svg" width="99.25" height="22" viewBox="0 0 180.45 40"><polygon fill="#185abd" points="' + $polygon + '"/><circle cx="20" cy="20" r="8" fill="white"/><path fill="#1e293b" fill-rule="evenodd" d="' + $svgPath.ToString() + '"/></svg>'
    [IO.File]::WriteAllText((Join-Path $logoDirectory 'GearOffice.svg'), $svg, $utf8)
} finally { $path.Dispose(); $family.Dispose() }
$frames = New-Object 'Collections.Generic.List[byte[]]'
$sizes = @(16, 32, 48, 256)
foreach ($size in $sizes) {
    $bitmap = New-Object Drawing.Bitmap($size, $size)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $stream = New-Object IO.MemoryStream
    $brush = New-Object Drawing.SolidBrush([Drawing.Color]::FromArgb(24,90,189))
    try {
        $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $graphics.Clear([Drawing.Color]::Transparent)
        $graphics.FillPolygon($brush, [Drawing.PointF[]]@(Gear-Points ($size/40.0)))
        $graphics.FillEllipse([Drawing.Brushes]::White, [single]($size*0.3), [single]($size*0.3), [single]($size*0.4), [single]($size*0.4))
        $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
        $frames.Add($stream.ToArray())
        if ($size -eq 48) { [IO.File]::WriteAllBytes((Join-Path $logoDirectory 'GearOffice_48.png'), $stream.ToArray()) }
        if ($size -eq 256) { [IO.File]::WriteAllBytes((Join-Path $logoDirectory 'GearOffice.png'), $stream.ToArray()) }
    } finally { $brush.Dispose(); $stream.Dispose(); $graphics.Dispose(); $bitmap.Dispose() }
}
function Write-Ico([string]$Path, [int[]]$IconSizes, [Collections.Generic.List[byte[]]]$IconFrames) {
    $ms = New-Object IO.MemoryStream
    $bw = New-Object IO.BinaryWriter($ms)
    try {
        $bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$IconSizes.Length)
        $off = 6 + 16 * $IconSizes.Length
        for ($i = 0; $i -lt $IconSizes.Length; $i++) {
            $dim = if ($IconSizes[$i] -eq 256) { 0 } else { $IconSizes[$i] }
            $bw.Write([byte]$dim); $bw.Write([byte]$dim); $bw.Write([byte]0); $bw.Write([byte]0)
            $bw.Write([uint16]1); $bw.Write([uint16]32); $bw.Write([uint32]$IconFrames[$i].Length); $bw.Write([uint32]$off)
            $off += $IconFrames[$i].Length
        }
        foreach ($fr in $IconFrames) { $bw.Write([byte[]]$fr) }
        $bw.Flush(); [IO.File]::WriteAllBytes($Path, $ms.ToArray())
    } finally { $bw.Dispose(); $ms.Dispose() }
}
Write-Ico $iconPath $sizes $frames

# Generate independent GearOffice file-association icons (Writer Blue, Spreadsheet Green, Presentation Orange).
$docIconDir = Join-Path $RepositoryRoot 'crates/ibis-office-app/icons/doc'
$docSpecs = @(
    @{ Name = 'gear_document.ico';     R = 37;  G = 99;  B = 235; Glyph = 'W' },
    @{ Name = 'gear_spreadsheet.ico';  R = 22;  G = 131; B = 74;  Glyph = 'X' },
    @{ Name = 'gear_presentation.ico'; R = 234; G = 88;  B = 12;  Glyph = 'P' }
)
foreach ($spec in $docSpecs) {
    $docFrames = New-Object 'Collections.Generic.List[byte[]]'
    foreach ($size in $sizes) {
        $bmp = New-Object Drawing.Bitmap($size, $size)
        $g = [Drawing.Graphics]::FromImage($bmp)
        $st = New-Object IO.MemoryStream
        $accent = [Drawing.Color]::FromArgb($spec.R, $spec.G, $spec.B)
        $accentBrush = New-Object Drawing.SolidBrush($accent)
        $paperBrush = New-Object Drawing.SolidBrush([Drawing.Color]::FromArgb(248, 250, 252))
        $borderPen = New-Object Drawing.Pen([Drawing.Color]::FromArgb(203, 213, 225), [single]([math]::Max(1.0, $size / 32.0)))
        $foldBrush = New-Object Drawing.SolidBrush([Drawing.Color]::FromArgb(226, 232, 240))
        $font = New-Object Drawing.Font('Segoe UI', [single]([math]::Max(6.0, $size * 0.34)), [Drawing.FontStyle]::Bold, [Drawing.GraphicsUnit]::Pixel)
        $sf = New-Object Drawing.StringFormat
        $sf.Alignment = [Drawing.StringAlignment]::Center
        $sf.LineAlignment = [Drawing.StringAlignment]::Center
        try {
            $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
            $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            $g.Clear([Drawing.Color]::Transparent)
            $px0 = [single]($size * 0.14); $py0 = [single]($size * 0.06)
            $pw  = [single]($size * 0.72); $ph  = [single]($size * 0.88)
            $fold = [single]($size * 0.20)
            $pagePts = [Drawing.PointF[]]@(
                (New-Object Drawing.PointF($px0, $py0)),
                (New-Object Drawing.PointF(($px0 + $pw - $fold), $py0)),
                (New-Object Drawing.PointF(($px0 + $pw), ($py0 + $fold))),
                (New-Object Drawing.PointF(($px0 + $pw), ($py0 + $ph))),
                (New-Object Drawing.PointF($px0, ($py0 + $ph)))
            )
            $g.FillPolygon($paperBrush, $pagePts)
            $g.DrawPolygon($borderPen, $pagePts)
            $foldPts = [Drawing.PointF[]]@(
                (New-Object Drawing.PointF(($px0 + $pw - $fold), $py0)),
                (New-Object Drawing.PointF(($px0 + $pw), ($py0 + $fold))),
                (New-Object Drawing.PointF(($px0 + $pw - $fold), ($py0 + $fold)))
            )
            $g.FillPolygon($foldBrush, $foldPts)
            $bandRect = New-Object Drawing.RectangleF($px0, [single]($py0 + $ph * 0.42), $pw, [single]($ph * 0.44))
            $g.FillRectangle($accentBrush, $bandRect)
            $g.DrawString($spec.Glyph, $font, [Drawing.Brushes]::White, $bandRect, $sf)
            $bmp.Save($st, [Drawing.Imaging.ImageFormat]::Png)
            $docFrames.Add($st.ToArray())
        } finally {
            $sf.Dispose(); $font.Dispose(); $foldBrush.Dispose(); $borderPen.Dispose()
            $paperBrush.Dispose(); $accentBrush.Dispose(); $st.Dispose(); $g.Dispose(); $bmp.Dispose()
        }
    }
    Write-Ico (Join-Path $docIconDir $spec.Name) $sizes $docFrames
}
Write-Output 'Generated GearOffice SVG, PNG (256/48), Windows app icon, and 3 independent document icons.'
