[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$destination = Join-Path (Split-Path $PSScriptRoot -Parent) 'apps/desktop/src-tauri/icons'
New-Item -ItemType Directory -Path $destination -Force | Out-Null
$bitmap = [Drawing.Bitmap]::new(256,256)
$graphics = [Drawing.Graphics]::FromImage($bitmap)
$background = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#173f35'))
$leaf = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#aade8a'))
$pen = [Drawing.Pen]::new($background,13)
try {
    $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $graphics.Clear([Drawing.Color]::Transparent)
    $outline = [Drawing.Drawing2D.GraphicsPath]::new()
    try {
        foreach ($corner in @(@(0,0,180,90),@(152,0,270,90),@(152,152,0,90),@(0,152,90,90))) {
            $outline.AddArc($corner[0],$corner[1],104,104,$corner[2],$corner[3])
        }
        $outline.CloseFigure()
        $graphics.FillPath($background,$outline)
    } finally { $outline.Dispose() }
    $points = [Drawing.Point[]]@([Drawing.Point]::new(54,174),[Drawing.Point]::new(77,83),[Drawing.Point]::new(192,48),[Drawing.Point]::new(172,164),[Drawing.Point]::new(83,196))
    $graphics.FillPolygon($leaf,$points)
    $pen.StartCap = $pen.EndCap = [Drawing.Drawing2D.LineCap]::Round
    $graphics.DrawLine($pen,72,184,168,85)
    $pen.Width = 9
    $graphics.DrawLine($pen,111,144,107,104)
    $graphics.DrawLine($pen,136,119,174,120)
    $png = Join-Path $destination 'icon.png'
    $bitmap.Save($png,[Drawing.Imaging.ImageFormat]::Png)
    # ICO directory with one original 256px PNG. No stock icon is embedded.
    $bytes = [IO.File]::ReadAllBytes($png)
    $stream = [IO.File]::Create((Join-Path $destination 'icon.ico'))
    $writer = [IO.BinaryWriter]::new($stream)
    try {
        $writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]1)
        $writer.Write([uint32]0); $writer.Write([uint16]1); $writer.Write([uint16]32)
        $writer.Write([uint32]$bytes.Length); $writer.Write([uint32]22); $writer.Write($bytes)
    } finally { $writer.Dispose() }
} finally {
    $pen.Dispose(); $background.Dispose(); $leaf.Dispose(); $graphics.Dispose(); $bitmap.Dispose()
}
Write-Output '독자 작성 아이콘을 생성했습니다.'
