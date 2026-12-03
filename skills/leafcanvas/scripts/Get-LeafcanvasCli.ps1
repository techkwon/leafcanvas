<#
.SYNOPSIS
  leafcanvas CLI 실행 파일을 찾거나, 없으면 GitHub 릴리스에서 내려받아 해시를 확인한 뒤 경로를 출력한다.
.DESCRIPTION
  찾는 순서: LEAFCANVAS_CLI 환경 변수 -> PATH의 leafcanvas -> 내려받아 둔 사본 -> 릴리스 내려받기.
  앞의 두 곳은 요청한 버전과 정확히 같을 때만 쓴다.
  표준 출력에는 실행 파일의 절대 경로 한 줄만 낸다(안내 문구는 표준 오류로 보낸다).
  Windows PowerShell 5.1과 PowerShell 7에서 동작한다. Windows 전용.

  내려받기와 압축 풀기는 InstallRoot 안의 임시 폴더에서 하므로 InstallRoot만 쓸 수 있으면 된다.
  <InstallRoot>\<버전> 폴더는 이 스크립트가 관리하며, 릴리스 파일과 같은 이름의 파일은 새로 덮어쓴다.

  해시 확인: 이 스크립트에 고정한 버전별 SHA-256이 있으면 그것과 대조하고(릴리스의 SHA256SUMS.txt도
  같아야 한다), 없는 새 버전은 릴리스의 SHA256SUMS.txt와만 대조한다. 후자는 전송 오류는 잡지만,
  릴리스 자체가 바뀐 경우까지 막지는 못한다.
.EXAMPLE
  pwsh -NoProfile -File ./scripts/Get-LeafcanvasCli.ps1
.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File ./scripts/Get-LeafcanvasCli.ps1 -SourceDir C:\Downloads\leafcanvas
#>
[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version = '0.1.0',
    [string]$InstallRoot = (Join-Path $env:LOCALAPPDATA 'leafcanvas\cli'),
    # A folder that already holds the release zip and SHA256SUMS.txt (for networks that block GitHub downloads).
    [string]$SourceDir,
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$Repository = 'techkwon/leafcanvas'
# SHA-256 of the release zip, pinned per version so a replaced release asset is detected.
$KnownZipHashes = @{
    '0.1.0' = '5b720e76dede40a7b9bd0fc51783a3f2b7337f9a218cb244f3b6a7fcc742166a'
}

# Notes go to stderr so stdout carries only the executable path, in-process or via pwsh -File.
function Write-Note([string]$Message) { [Console]::Error.WriteLine($Message) }

if ($env:OS -ne 'Windows_NT') {
    throw 'leafcanvas CLI는 Windows용만 있습니다. 웹 버전을 쓰세요: https://techkwon.github.io/leafcanvas/'
}

function Get-FullPath([string]$Path) {
    return [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path))
}

function Test-Cli([string]$Path) {
    if (-not $Path -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    try {
        $out = & $Path --version 2>$null
        return ($LASTEXITCODE -eq 0 -and "$out".Trim() -eq "leafcanvas $Version")
    } catch { return $false }
}

if (-not $Force) {
    if ($env:LEAFCANVAS_CLI) {
        $candidate = Get-FullPath $env:LEAFCANVAS_CLI
        if (Test-Cli $candidate) { Write-Output $candidate; return }
        Write-Note "LEAFCANVAS_CLI가 가리키는 파일이 leafcanvas $Version 이 아니어서 쓰지 않습니다: $candidate"
    }
    $onPath = Get-Command leafcanvas -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($onPath) {
        if (Test-Cli $onPath.Source) { Write-Output $onPath.Source; return }
        Write-Note "PATH의 leafcanvas가 $Version 이 아니어서 쓰지 않습니다: $($onPath.Source)"
    }
}

$InstallRoot = Get-FullPath $InstallRoot
$targetDir = Join-Path $InstallRoot $Version
$targetExe = Join-Path $targetDir 'leafcanvas.exe'
if (-not $Force -and (Test-Cli $targetExe)) {
    Write-Output $targetExe
    return
}

$asset = "leafcanvas-cli-$Version-windows-x64.zip"
$base = "https://github.com/$Repository/releases/download/v$Version"
# Download and unpack inside InstallRoot so only that folder needs to be writable (no system temp).
$work = Join-Path $InstallRoot (".download-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work -Force | Out-Null
try {
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    }
    $zipPath = Join-Path $work $asset
    $sumPath = Join-Path $work 'SHA256SUMS.txt'
    if ($SourceDir) {
        $SourceDir = Get-FullPath $SourceDir
        foreach ($name in $asset, 'SHA256SUMS.txt') {
            $from = Join-Path $SourceDir $name
            if (-not (Test-Path -LiteralPath $from -PathType Leaf)) { throw "SourceDir에 $name 파일이 없습니다: $SourceDir" }
            Copy-Item -LiteralPath $from -Destination $work
        }
        Write-Note "내려받아 둔 파일을 씁니다: $SourceDir"
    } else {
        Write-Note "leafcanvas CLI $Version 내려받는 중: $base/$asset"
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset" -OutFile $zipPath
            Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS.txt" -OutFile $sumPath
        } catch {
            # Some networks block the release-asset CDN; the GitHub CLI downloads through the API instead.
            $gh = Get-Command gh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
            if (-not $gh) { throw "내려받기에 실패했습니다: $($_.Exception.Message)" }
            Write-Note '직접 내려받기에 실패해 GitHub CLI(gh)로 다시 받습니다.'
            Remove-Item -LiteralPath $zipPath, $sumPath -Force -ErrorAction SilentlyContinue
            & $gh.Source release download "v$Version" -R $Repository -p $asset -p 'SHA256SUMS.txt' -D $work --clobber
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $zipPath) -or -not (Test-Path -LiteralPath $sumPath)) {
                throw "gh로도 내려받지 못했습니다. 브라우저로 $base 에서 $asset 과 SHA256SUMS.txt를 한 폴더에 받은 뒤 -SourceDir <그 폴더>로 다시 실행하세요."
            }
        }
    }

    $listed = $null
    foreach ($line in Get-Content -LiteralPath $sumPath) {
        $parts = $line.Trim() -split '\s+', 2
        if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $asset) { $listed = $parts[0].ToLowerInvariant() }
    }
    if (-not $listed) { throw "SHA256SUMS.txt에 $asset 항목이 없습니다." }
    $pinned = $KnownZipHashes[$Version]
    if ($pinned -and $listed -ne $pinned) { throw "SHA256SUMS.txt의 해시가 이 스크립트에 고정된 값과 달라 멈춥니다." }
    $expected = if ($pinned) { $pinned } else { $listed }
    if (-not $pinned) { Write-Note "주의: $Version 은 고정 해시가 없어 릴리스의 SHA256SUMS.txt와만 대조합니다." }
    $actual = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) { throw "해시가 맞지 않아 멈춥니다. 기대 $expected, 실제 $actual" }

    $unpack = Join-Path $work 'unpack'
    Expand-Archive -LiteralPath $zipPath -DestinationPath $unpack
    if (-not (Test-Path -LiteralPath (Join-Path $unpack 'leafcanvas.exe') -PathType Leaf)) { throw '압축 파일 안에 leafcanvas.exe가 없습니다.' }

    # <InstallRoot>\<version> is managed by this script: files named like the release files are replaced,
    # anything else in the folder is left alone.
    New-Item -ItemType Directory -Path $targetDir -Force | Out-Null
    foreach ($item in Get-ChildItem -LiteralPath $unpack -File) {
        Copy-Item -LiteralPath $item.FullName -Destination (Join-Path $targetDir $item.Name) -Force
    }
    if (-not (Test-Cli $targetExe)) {
        throw "내려받은 실행 파일을 실행하지 못했습니다(백신이 막았을 수 있습니다): $targetExe"
    }
    Write-Note "설치 완료: $targetExe"
    Write-Output $targetExe
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
