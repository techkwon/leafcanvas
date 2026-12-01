[CmdletBinding()]
param()
# Renders the MSIX logo set from the project's own icon drawing
# (same shapes as scripts/Generate-DesktopIcon.ps1, drawn on a 256 unit grid).
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.Drawing
$destination = Join-Path $PSScriptRoot 'Assets'
New-Item -ItemType Directory -Path $destination -Force | Out-Null

function Save-Icon([int]$Size, [string]$Name) {
    $bitmap = [Drawing.Bitmap]::new($Size, $Size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $background = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#173f35'))
    $leaf = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#aade8a'))
    $pen = [Drawing.Pen]::new($background, 13)
    try {
        $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.Clear([Drawing.Color]::Transparent)
        $graphics.ScaleTransform($Size / 256.0, $Size / 256.0)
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
        $bitmap.Save((Join-Path $destination $Name), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $pen.Dispose(); $background.Dispose(); $leaf.Dispose(); $graphics.Dispose(); $bitmap.Dispose()
    }
}

Get-ChildItem -LiteralPath $destination -Filter '*.png' | Remove-Item -Force
$count = 0
# Base logical sizes: StoreLogo 50, Square44x44Logo 44, Square150x150Logo 150.
foreach ($logo in @(@('StoreLogo',50), @('Square44x44Logo',44), @('Square150x150Logo',150))) {
    foreach ($scale in 100, 200, 400) {
        Save-Icon ([int]($logo[1] * $scale / 100)) "$($logo[0]).scale-$scale.png"; $count++
    }
}
# Taskbar / Start list / Explorer icons; unplated copies avoid the system backplate.
foreach ($target in 16, 24, 32, 48, 256) {
    Save-Icon $target "Square44x44Logo.targetsize-$target.png"; $count++
    Save-Icon $target "Square44x44Logo.targetsize-${target}_altform-unplated.png"; $count++
}
Write-Output "MSIX 로고 ${count}개를 만들었습니다: $destination"
