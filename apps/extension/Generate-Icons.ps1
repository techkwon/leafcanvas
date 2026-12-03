[CmdletBinding()]
param()
# Renders the extension icons from the project's own icon drawing
# (same shapes as scripts/Generate-DesktopIcon.ps1, drawn on a 256 unit grid).
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.Drawing
$destination = Join-Path $PSScriptRoot 'icons'
New-Item -ItemType Directory -Path $destination -Force | Out-Null

function Save-Icon([int]$Size, [string]$Path) {
    $bitmap = [Drawing.Bitmap]::new($Size, $Size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $background = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#173f35'))
    $leaf = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#aade8a'))
    $pen = [Drawing.Pen]::new($background, 13)
    try {
        $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.Clear([Drawing.Color]::Transparent)
        # The 128px store icon keeps a 16px transparent margin around 96px of
        # artwork, as the Chrome Web Store recommends; toolbar sizes fill the square.
        $inset = if ($Size -eq 128) { 16 } else { 0 }
        $graphics.TranslateTransform($inset, $inset)
        $graphics.ScaleTransform(($Size - 2 * $inset) / 256.0, ($Size - 2 * $inset) / 256.0)
        $outline = [Drawing.Drawing2D.GraphicsPath]::new()
        try {
            foreach ($corner in @(@(0,0,180,90),@(152,0,270,90),@(152,152,0,90),@(0,152,90,90))) {
                $outline.AddArc($corner[0],$corner[1],104,104,$corner[2],$corner[3])
            }
            $outline.CloseFigure()
            $graphics.FillPath($background, $outline)
        } finally { $outline.Dispose() }
        $points = [Drawing.Point[]]@([Drawing.Point]::new(54,174),[Drawing.Point]::new(77,83),[Drawing.Point]::new(192,48),[Drawing.Point]::new(172,164),[Drawing.Point]::new(83,196))
        $graphics.FillPolygon($leaf, $points)
        $pen.StartCap = $pen.EndCap = [Drawing.Drawing2D.LineCap]::Round
        $graphics.DrawLine($pen,72,184,168,85)
        $pen.Width = 9
        $graphics.DrawLine($pen,111,144,107,104)
        $graphics.DrawLine($pen,136,119,174,120)
        $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $pen.Dispose(); $background.Dispose(); $leaf.Dispose(); $graphics.Dispose(); $bitmap.Dispose()
    }
}

foreach ($size in 16, 32, 48, 128) {
    Save-Icon $size (Join-Path $destination "icon-$size.png")
}
Write-Output "확장 아이콘 4개를 만들었습니다: $destination"
