# Rebuild the original Prism icon from vector-like drawing geometry, entirely offline.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$assets = Join-Path $root 'assets'
if (!(Test-Path -LiteralPath $assets -PathType Container)) { throw 'assets directory missing' }
function Pt([single]$x,[single]$y) { [Drawing.PointF]::new($x,$y) }
function Color([string]$hex) { [Drawing.ColorTranslator]::FromHtml($hex) }
function Polygon($g,[string]$hex,[Drawing.PointF[]]$points) {
    $brush=[Drawing.SolidBrush]::new((Color $hex))
    try { $g.FillPolygon($brush,$points) } finally { $brush.Dispose() }
}
function RoundedRect([single]$left,[single]$top,[single]$size,[single]$radius) {
    $d=$radius*2
    $p=[Drawing.Drawing2D.GraphicsPath]::new()
    $p.AddArc($left,$top,$d,$d,180,90)
    $p.AddArc($left+$size-$d,$top,$d,$d,270,90)
    $p.AddArc($left+$size-$d,$top+$size-$d,$d,$d,0,90)
    $p.AddArc($left,$top+$size-$d,$d,$d,90,90)
    $p.CloseFigure()
    return $p
}
# Render once at 4x resolution; downsample to each Windows icon size.
$master=[Drawing.Bitmap]::new(1024,1024,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g=[Drawing.Graphics]::FromImage($master)
try {
    $g.Clear([Drawing.Color]::Transparent)
    $g.SmoothingMode=[Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.ScaleTransform(4,4)
    # Classic 2000s-style metallic optical disc, with beveled rim and
    # softly colored chrome reflections. The disc and play prism are original.
    $shadow=[Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(55,7,12,25))
    $rim=[Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.RectangleF]::new(8,8,240,240),(Color '#EDF4FA'),(Color '#425166'),[single]135)
    $disc=[Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.RectangleF]::new(17,17,222,222),(Color '#EAF3FA'),(Color '#A3B4C7'),[single]135)
    $blend=[Drawing.Drawing2D.ColorBlend]::new(7)
    $blend.Colors=[Drawing.Color[]]@((Color '#F7FCFF'),(Color '#A5B6C5'),(Color '#D9E7F1'),(Color '#F9FCFF'),(Color '#95A8BE'),(Color '#DFDCF0'),(Color '#64758A'))
    $blend.Positions=[single[]]@(0,0.17,0.34,0.47,0.64,0.81,1)
    $disc.InterpolationColors=$blend
    $bright=[Drawing.Pen]::new([Drawing.Color]::FromArgb(205,245,251,255),[single]2.6)
    $dark=[Drawing.Pen]::new([Drawing.Color]::FromArgb(180,46,64,86),[single]3)
    try {
        $g.FillEllipse($shadow,12,16,240,240)
        $g.FillEllipse($rim,8,8,240,240)
        $g.FillEllipse($disc,17,17,222,222)
        $g.DrawEllipse($dark,8,8,240,240)
        $g.DrawEllipse($bright,17,17,222,222)
        $g.DrawArc($bright,23,23,210,210,200,105)
        $g.DrawArc($dark,20,20,216,216,12,100)
    } finally { $shadow.Dispose();$rim.Dispose();$disc.Dispose();$bright.Dispose();$dark.Dispose() }

    # Soft diffraction bands suggest an optical disc without fussy detail.
    $iris=[Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(55,108,206,240))
    $violet=[Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(38,138,111,205))
    $track=[Drawing.Pen]::new([Drawing.Color]::FromArgb(82,78,101,124),[single]1.7)
    try {
        $g.FillPie($iris,22,22,212,212,214,44)
        $g.FillPie($violet,22,22,212,212,26,43)
        $g.DrawEllipse($track,47,47,162,162)
        $g.DrawEllipse($track,64,64,128,128)
        $g.DrawEllipse($track,102,102,52,52)
    } finally { $iris.Dispose();$violet.Dispose();$track.Dispose() }

    # Thick navy bevel outlines a bold play triangle, then glassy cyan/purple
    # facets. No thin negative gaps: it remains a clear play glyph at 16 px.
    Polygon $g '#52627B' @((Pt 76 51),(Pt 207 132),(Pt 76 213))
    Polygon $g '#203950' @((Pt 70 42),(Pt 207 128),(Pt 70 210))
    Polygon $g '#6CDBF4' @((Pt 82 56),(Pt 190 128),(Pt 111 128))
    Polygon $g '#3479D5' @((Pt 82 56),(Pt 111 128),(Pt 82 192))
    Polygon $g '#705AD9' @((Pt 111 128),(Pt 190 128),(Pt 82 192))
    Polygon $g '#AB91F4' @((Pt 111 128),(Pt 190 128),(Pt 102 178))
    Polygon $g '#B7F5FF' @((Pt 82 56),(Pt 190 128),(Pt 159 111),(Pt 88 68))
    Polygon $g '#DBF9FF' @((Pt 82 56),(Pt 111 128),(Pt 105 127),(Pt 82 71))
    # Broad glossy top-left reflection of the rim, preserving the glyph.
    $shine=[Drawing.Pen]::new([Drawing.Color]::FromArgb(190,255,255,255),[single]3.4)
    try { $g.DrawArc($shine,11,11,234,234,204,82) } finally { $shine.Dispose() }
} finally { $g.Dispose() }

$frames=[Collections.Generic.List[byte[]]]::new()
$sizes=@(16,20,24,32,40,48,64,96,128,256)
try {
    foreach ($s in $sizes) {
        $bitmap=[Drawing.Bitmap]::new($s,$s,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $canvas=[Drawing.Graphics]::FromImage($bitmap)
        $stream=[IO.MemoryStream]::new()
        try {
            $canvas.Clear([Drawing.Color]::Transparent)
            $canvas.CompositingMode=[Drawing.Drawing2D.CompositingMode]::SourceCopy
            $canvas.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $canvas.PixelOffsetMode=[Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $canvas.DrawImage($master,[Drawing.Rectangle]::new(0,0,$s,$s))
            $bitmap.Save($stream,[Drawing.Imaging.ImageFormat]::Png)
            $frames.Add($stream.ToArray())
            if ($s -eq 256) { [IO.File]::WriteAllBytes((Join-Path $assets 'prism.png'),$frames[$frames.Count-1]) }
        } finally { $stream.Dispose();$canvas.Dispose();$bitmap.Dispose() }
    }
} finally { $master.Dispose() }

# Windows Vista+ supports PNG resources in ICO files, including all of these sizes.
$ico=[IO.MemoryStream]::new()
$writer=[IO.BinaryWriter]::new($ico)
try {
    $writer.Write([uint16]0);$writer.Write([uint16]1);$writer.Write([uint16]$sizes.Count)
    $offset=6+16*$sizes.Count
    for ($i=0; $i -lt $sizes.Count; $i++) {
        $s=$sizes[$i]
        $dimension=[byte]$(if ($s -eq 256) { 0 } else { $s })
        $writer.Write($dimension);$writer.Write($dimension)
        $writer.Write([byte]0);$writer.Write([byte]0)
        $writer.Write([uint16]1);$writer.Write([uint16]32)
        $writer.Write([uint32]$frames[$i].Length);$writer.Write([uint32]$offset)
        $offset+=$frames[$i].Length
    }
    foreach ($frame in $frames) { $writer.Write([byte[]]$frame) }
    $writer.Flush()
    [IO.File]::WriteAllBytes((Join-Path $assets 'prism.ico'),$ico.ToArray())
} finally { $writer.Dispose();$ico.Dispose() }
Write-Host ('Generated {0} original icon frames.' -f $sizes.Count)
