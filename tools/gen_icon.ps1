# Draws the rztray mark (the letters "rz" on a pink rounded square, as in
# assets/icon.svg) at every icon size and writes res/rztray.ico. Each size is
# drawn at its own pixel size with grid-fitted text, not scaled from one
# bitmap, so 16 px stays legible. 256 px is stored as PNG, the others as
# 32-bit DIBs. The build only uses the committed .ico; rerun this after
# changing the drawing:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\gen_icon.ps1 [-Preview <folder>]
#
# -Preview also writes each size as <folder>\rztray-<size>.png.
# Needs Windows (System.Drawing and the Segoe UI font). Same machine and
# font version, same bytes.

param(
    [string]$Out = (Join-Path $PSScriptRoot '..\res\rztray.ico'),
    [string]$Preview = ''
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$sizes = 16, 20, 24, 32, 40, 48, 64, 256
$pink = [System.Drawing.Color]::FromArgb(255, 0xdb, 0x27, 0x77)
$white = [System.Drawing.Color]::White

function New-RoundedSquare([float]$size, [float]$radius) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $radius
    $p.AddArc(0, 0, $d, $d, 180, 90)
    $p.AddArc($size - $d, 0, $d, $d, 270, 90)
    $p.AddArc($size - $d, $size - $d, $d, $d, 0, 90)
    $p.AddArc(0, $size - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

function Draw-Mark([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality

    # The SVG's corner: rx 14 on 64.
    $shape = New-RoundedSquare $size ($size * 14.0 / 64.0)
    $brush = New-Object System.Drawing.SolidBrush $pink
    $g.FillPath($brush, $shape)

    # Lowercase letters: a large em so the x-height fills the square.
    $em = [Math]::Round($size * 0.8)
    $font = New-Object System.Drawing.Font 'Segoe UI', $em, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
    $fmt = [System.Drawing.StringFormat]::GenericTypographic
    $text = 'rz'

    # Ink bounds of the glyphs, to centre what is drawn rather than the
    # line box (which has room for ascenders and descenders).
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddString($text, $font.FontFamily, [int]$font.Style, $em, (New-Object System.Drawing.PointF 0, 0), $fmt)
    $b = $path.GetBounds()
    $x = [Math]::Round(($size - $b.Width) / 2 - $b.X)
    $y = [Math]::Round(($size - $b.Height) / 2 - $b.Y)

    $ink = New-Object System.Drawing.SolidBrush $white
    if ($size -ge 64) {
        # Large sizes: the outline itself, smooth.
        $m = New-Object System.Drawing.Drawing2D.Matrix
        $m.Translate($x, $y)
        $path.Transform($m)
        $g.FillPath($ink, $path)
    } else {
        # Small sizes: hinted text, snapped to the pixel grid.
        $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.DrawString($text, $font, $ink, [float]$x, [float]$y, $fmt)
    }
    $g.Dispose()
    $bmp
}

function Get-Png($bmp) {
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $ms.ToArray()
}

# BITMAPINFOHEADER (height doubled for the mask), bottom-up BGRA rows, then
# the 1-bit AND mask (set where fully transparent), rows padded to 4 bytes.
function Get-Dib($bmp) {
    $n = $bmp.Width
    $ms = New-Object System.IO.MemoryStream
    $w = New-Object System.IO.BinaryWriter $ms
    $maskStride = [int]([Math]::Floor(($n + 31) / 32) * 4)
    $w.Write([int32]40); $w.Write([int32]$n); $w.Write([int32](2 * $n))
    $w.Write([int16]1); $w.Write([int16]32); $w.Write([int32]0)
    $w.Write([int32]($n * $n * 4 + $maskStride * $n))
    $w.Write([int32]0); $w.Write([int32]0); $w.Write([int32]0); $w.Write([int32]0)
    for ($row = $n - 1; $row -ge 0; $row--) {
        for ($col = 0; $col -lt $n; $col++) {
            $c = $bmp.GetPixel($col, $row)
            $w.Write([byte]$c.B); $w.Write([byte]$c.G); $w.Write([byte]$c.R); $w.Write([byte]$c.A)
        }
    }
    for ($row = $n - 1; $row -ge 0; $row--) {
        $bytes = New-Object byte[] $maskStride
        for ($col = 0; $col -lt $n; $col++) {
            if ($bmp.GetPixel($col, $row).A -eq 0) {
                $bytes[[int][Math]::Floor($col / 8)] = $bytes[[int][Math]::Floor($col / 8)] -bor (0x80 -shr ($col % 8))
            }
        }
        $w.Write($bytes)
    }
    $w.Flush()
    $ms.ToArray()
}

$images = @()
foreach ($s in $sizes) {
    $bmp = Draw-Mark $s
    if ($Preview) {
        New-Item -ItemType Directory -Force $Preview | Out-Null
        [System.IO.File]::WriteAllBytes((Join-Path $Preview "rztray-$s.png"), (Get-Png $bmp))
    }
    $data = if ($s -ge 256) { Get-Png $bmp } else { Get-Dib $bmp }
    $images += , @($s, $data)
    $bmp.Dispose()
}

# ICONDIR, one ICONDIRENTRY per image, then the images.
$ms = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $ms
$w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($img in $images) {
    $s = $img[0]; $data = $img[1]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$dim); $w.Write([byte]$dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([int16]1); $w.Write([int16]32)
    $w.Write([int32]$data.Length); $w.Write([int32]$offset)
    $offset += $data.Length
}
foreach ($img in $images) { $w.Write([byte[]]$img[1]) }
$w.Flush()
$full = [System.IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force (Split-Path $full) | Out-Null
[System.IO.File]::WriteAllBytes($full, $ms.ToArray())
Write-Output "wrote $full ($($ms.Length) bytes)"
