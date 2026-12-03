<#
.SYNOPSIS
  leafcanvas 스킬을 Claude Code·Codex·Antigravity의 사용자 스킬 폴더에 복사한다.
.DESCRIPTION
  복사 위치(사용자 폴더 기준):
    claude       ~/.claude/skills/leafcanvas
    codex        ~/.codex/skills/leafcanvas  (CODEX_HOME이 있으면 그 아래)
    antigravity  ~/.gemini/antigravity-cli/skills/leafcanvas, ~/.gemini/antigravity/skills/leafcanvas
  이미 있는 leafcanvas 스킬은 -Force일 때만 바꾼다. 새 사본을 먼저 만든 뒤 바꾸며, 다른 스킬은 건드리지 않는다.
.EXAMPLE
  pwsh -NoProfile -File skills/install.ps1                 # 세 곳 모두
  pwsh -NoProfile -File skills/install.ps1 -Agent codex    # 한 곳만
  pwsh -NoProfile -File skills/install.ps1 -Force          # 기존 leafcanvas 스킬을 새 판으로 바꾸기
  powershell -NoProfile -ExecutionPolicy Bypass -File skills/install.ps1   # Windows PowerShell 5.1
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [ValidateSet('claude', 'codex', 'antigravity')]
    [string[]]$Agent = @('claude', 'codex', 'antigravity'),
    [switch]$Force
)

$ErrorActionPreference = 'Stop'

$source = Join-Path $PSScriptRoot 'leafcanvas'
if (-not (Test-Path -LiteralPath (Join-Path $source 'SKILL.md'))) { throw "스킬 원본이 없습니다: $source" }

# Follow links and junctions on every path segment and return the real absolute path (read-only).
function Resolve-RealPath([string]$Path, [int]$Depth = 0) {
    if ($Depth -gt 32) { throw "링크가 너무 깊게 이어져 경로를 확인할 수 없습니다: $Path" }
    $full = [IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
    $root = [IO.Path]::GetPathRoot($full)
    $current = $root.TrimEnd('\', '/')
    foreach ($segment in @($full.Substring($root.Length) -split '[\\/]' | Where-Object { $_ })) {
        $current = $current + '\' + $segment
        # A segment that does not exist yet is fine; any other lookup error stops the check (fail safe).
        $item = $null
        try { $item = Get-Item -LiteralPath $current -Force -ErrorAction Stop } catch [System.Management.Automation.ItemNotFoundException] { $item = $null }
        if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            $target = @($item.Target) | Where-Object { $_ } | Select-Object -First 1
            if (-not $target) { throw "링크 대상을 확인할 수 없습니다: $current" }
            if (-not [IO.Path]::IsPathRooted($target)) { $target = Join-Path (Split-Path $current -Parent) $target }
            $current = Resolve-RealPath $target ($Depth + 1)
        }
    }
    return $current
}

$sourceReal = Resolve-RealPath $source

# True when $Path is the source folder, inside it, or contains it, judged on real paths.
function Test-Overlap([string]$Path) {
    $destReal = Resolve-RealPath $Path
    $a = $destReal.ToLowerInvariant(); $b = $sourceReal.ToLowerInvariant()
    return ($a -eq $b -or $a.StartsWith($b + '\') -or $b.StartsWith($a + '\'))
}

$homeDir = [Environment]::GetFolderPath('UserProfile')
$codexHome = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $homeDir '.codex' }
$targets = @()
foreach ($a in $Agent) {
    switch ($a) {
        'claude' { $targets += Join-Path $homeDir '.claude\skills' }
        'codex' { $targets += Join-Path $codexHome 'skills' }
        'antigravity' {
            $targets += Join-Path $homeDir '.gemini\antigravity-cli\skills'
            $targets += Join-Path $homeDir '.gemini\antigravity\skills'
        }
    }
}

foreach ($root in $targets) {
    $dest = Join-Path $root 'leafcanvas'
    try { $overlap = Test-Overlap $dest } catch { Write-Warning "설치 위치를 확인하지 못해 건너뜀: $dest ($($_.Exception.Message))"; continue }
    if ($overlap) { Write-Warning "원본과 설치 위치가 같거나 겹쳐 건너뜀: $dest"; continue }
    if ((Test-Path -LiteralPath $dest) -and -not $Force) { Write-Warning "이미 있어 건너뜀(-Force로 바꾸기): $dest"; continue }
    if (-not $PSCmdlet.ShouldProcess($dest, 'leafcanvas 스킬 설치')) { continue }

    New-Item -ItemType Directory -Path $root -Force | Out-Null
    $id = [guid]::NewGuid().ToString('N')
    $staging = Join-Path $root ".leafcanvas-new-$id"
    $backup = Join-Path $root ".leafcanvas-old-$id"
    $hadOld = Test-Path -LiteralPath $dest
    try {
        Copy-Item -LiteralPath $source -Destination $staging -Recurse
        if ($hadOld) { Move-Item -LiteralPath $dest -Destination $backup }
        Move-Item -LiteralPath $staging -Destination $dest
    } catch {
        # Put the previous install back if the new copy could not take its place.
        if ($hadOld -and -not (Test-Path -LiteralPath $dest) -and (Test-Path -LiteralPath $backup)) {
            Move-Item -LiteralPath $backup -Destination $dest
        }
        Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
        throw
    }
    if ($hadOld) { Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue }
    Write-Host "설치: $dest"
}
