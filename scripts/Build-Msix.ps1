[CmdletBinding()]
param(
    # Folder with the already built app (leafcanvas.exe and resources). Not rebuilt here.
    [Parameter(Mandatory)][string]$Payload,
    # Partner Center > Product identity > Package/Identity/Name
    [Parameter(Mandatory)][string]$IdentityName,
    # Partner Center > Product identity > Package/Identity/Publisher (CN=...)
    [Parameter(Mandatory)][string]$Publisher,
    # Partner Center > Product identity > Package/Properties/PublisherDisplayName
    [Parameter(Mandatory)][string]$PublisherDisplayName,
    # Four parts; the Store reserves the fourth (must be 0). Default: tauri.conf.json x.y.z.0
    [string]$Version,
    # Must equal the name reserved in Partner Center.
    [string]$DisplayName = 'leafcanvas',
    [string]$Description,
    [string]$Executable = 'leafcanvas.exe',
    [string]$Output,
    # Keep the staging and unpack folders for inspection.
    [switch]$KeepWork
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Fail([string]$Message) { throw "MSIX 빌드 실패: $Message" }

function Find-SdkTool([string]$Name) {
    # Newest installed Windows 10/11 SDK that ships the x64 tool.
    $roots = @()
    try {
        $roots += (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots' -ErrorAction Stop).KitsRoot10
    } catch { }
    $roots += Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10'
    foreach ($root in ($roots | Where-Object { $_ } | Select-Object -Unique)) {
        $bin = Join-Path $root 'bin'
        if (!(Test-Path -LiteralPath $bin)) { continue }
        $found = Get-ChildItem -LiteralPath $bin -Directory |
            Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' -and (Test-Path -LiteralPath (Join-Path $_.FullName "x64\$Name")) } |
            Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
        if ($found) { return Join-Path $found.FullName "x64\$Name" }
    }
    Fail "Windows SDK에서 $Name 을(를) 찾지 못했습니다. Windows SDK(앱 패키징 도구)가 설치되어 있는지 확인하세요."
}

function Invoke-Tool([string]$Tool, [string[]]$Arguments, [string]$What) {
    $log = & $Tool @Arguments 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE -ne 0) {
        $log | ForEach-Object { [Console]::Error.WriteLine($_) }
        Fail "$What 단계가 종료 코드 $LASTEXITCODE(으)로 끝났습니다."
    }
    return $log
}

function Get-Architecture([string]$Path) {
    # PE header machine field.
    $stream = [IO.File]::OpenRead($Path)
    try {
        $reader = [IO.BinaryReader]::new($stream)
        if ($reader.ReadUInt16() -ne 0x5A4D) { Fail '실행 파일이 Windows 실행 파일 형식이 아닙니다.' }
        $stream.Position = 0x3C
        $stream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550) { Fail '실행 파일의 PE 머리말을 읽지 못했습니다.' }
        switch ($reader.ReadUInt16()) {
            0x8664 { 'x64' } 0xAA64 { 'arm64' } 0x014C { 'x86' }
            default { Fail '지원하지 않는 실행 파일 아키텍처입니다.' }
        }
    } finally { $stream.Dispose() }
}

function Get-Sha([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }

$repo = Split-Path $PSScriptRoot -Parent
$msix = Join-Path $repo 'apps/desktop/msix'
$template = Join-Path $msix 'AppxManifest.template.xml'
$assets = Join-Path $msix 'Assets'
$config = Get-Content -LiteralPath (Join-Path $repo 'apps/desktop/src-tauri/tauri.conf.json') -Raw -Encoding utf8 | ConvertFrom-Json

# --- inputs ---
if (!(Test-Path -LiteralPath $Payload -PathType Container)) { Fail "앱 폴더가 없습니다: $Payload" }
$Payload = (Resolve-Path -LiteralPath $Payload).Path
$sourceExe = Join-Path $Payload $Executable
if (!(Test-Path -LiteralPath $sourceExe -PathType Leaf)) { Fail "앱 폴더에 $Executable 이(가) 없습니다." }
if (!(Test-Path -LiteralPath $template -PathType Leaf)) { Fail '매니페스트 템플릿이 없습니다.' }
if (!(Test-Path -LiteralPath $assets -PathType Container) -or !(Get-ChildItem -LiteralPath $assets -Filter '*.png')) {
    Fail '로고가 없습니다. 먼저 apps/desktop/msix/Generate-Assets.ps1 을 실행하세요.'
}
foreach ($reserved in 'AppxManifest.xml', 'AppxBlockMap.xml', 'AppxSignature.p7x', '[Content_Types].xml', 'resources.pri', 'Assets', 'AppxMetadata') {
    if (Test-Path -LiteralPath (Join-Path $Payload $reserved)) { Fail "앱 폴더에 패키지 예약 이름이 있습니다: $reserved" }
}
if ($IdentityName -notmatch '^[A-Za-z0-9.\-]{3,50}$') { Fail 'IdentityName은 영문·숫자·마침표·하이픈 3~50자여야 합니다. Partner Center 값을 그대로 붙여 넣으세요.' }
if ($Publisher -notmatch '^(CN|L|O|OU|E|C|S|STREET|T|G|I|SN|DC|SERIALNUMBER|Description|PostalCode|POBox|Phone|X21Address|dnQualifier|(OID\.(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*))+))=.+') {
    Fail 'Publisher는 CN=... 형식이어야 합니다. Partner Center 값을 그대로 붙여 넣으세요.'
}
if ([string]::IsNullOrWhiteSpace($PublisherDisplayName)) { Fail 'PublisherDisplayName이 비어 있습니다.' }
if ([string]::IsNullOrWhiteSpace($DisplayName) -or $DisplayName.Length -gt 256) { Fail 'DisplayName은 1~256자여야 합니다.' }
if (!$Description) { $Description = $config.bundle.shortDescription }
if ([string]::IsNullOrWhiteSpace($Description) -or $Description.Length -gt 2048) { Fail 'Description은 1~2048자여야 합니다.' }
if (!$Version) {
    if ($config.version -notmatch '^\d+\.\d+\.\d+$') { Fail 'tauri.conf.json의 version이 x.y.z 형식이 아닙니다. -Version으로 직접 지정하세요.' }
    $Version = "$($config.version).0"
}
if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') { Fail '버전은 네 부분(x.y.z.0)이어야 합니다.' }
$parts = $Version.Split('.') | ForEach-Object { [long]$_ }
if ($parts | Where-Object { $_ -gt 65535 }) { Fail '버전의 각 부분은 0~65535여야 합니다.' }
if ($parts[3] -ne 0) { Fail '버전의 네 번째 부분은 스토어가 쓰므로 0이어야 합니다.' }
if ($parts[0] -eq 0) {
    Write-Warning "버전 $Version 은(는) 첫 부분이 0입니다. 스토어는 첫 부분이 0인 패키지를 받지 않습니다. 제출용은 -Version 1.0.0.0 처럼 지정하세요."
}
$architecture = Get-Architecture $sourceExe
if (!$Output) { $Output = Join-Path $repo "target/store/${IdentityName}_${Version}_$architecture.msix" }
$Output = [IO.Path]::GetFullPath($Output, (Get-Location).Path)
if ([IO.Path]::GetExtension($Output) -ne '.msix') { Fail '출력 파일 확장자는 .msix 여야 합니다.' }
if (Test-Path -LiteralPath $Output) { Fail "출력 파일이 이미 있습니다. 덮어쓰지 않습니다: $Output" }

$makeappx = Find-SdkTool 'makeappx.exe'
$makepri = Find-SdkTool 'makepri.exe'

# --- stage ---
$stamp = "$(Get-Date -Format 'yyyyMMdd-HHmmss')-$PID"
$work = Join-Path $repo "target/msix-work-$stamp"
$stage = Join-Path $work 'stage'
$unpacked = Join-Path $work 'unpacked'
if (Test-Path -LiteralPath $work) { Fail "작업 폴더가 이미 있습니다: $work" }
New-Item -ItemType Directory -Path $stage -Force | Out-Null
$done = $false
try {
    Copy-Item -Path (Join-Path $Payload '*') -Destination $stage -Recurse -Force
    Copy-Item -LiteralPath $assets -Destination (Join-Path $stage 'Assets') -Recurse

    $manifest = Get-Content -LiteralPath $template -Raw -Encoding utf8
    $values = @{
        IdentityName = $IdentityName; Publisher = $Publisher; Version = $Version; Architecture = $architecture
        DisplayName = $DisplayName; PublisherDisplayName = $PublisherDisplayName; Description = $Description; Executable = $Executable
    }
    foreach ($key in $values.Keys) {
        $manifest = $manifest.Replace("{{$key}}", [Security.SecurityElement]::Escape([string]$values[$key]))
    }
    # Drop template comments, then make sure nothing is left unfilled.
    $manifest = [regex]::Replace($manifest, '(?s)<!--.*?-->\r?\n?', '')
    if ($manifest -match '\{\{[^}]*\}\}') { Fail "매니페스트에 채우지 못한 자리가 남았습니다: $($Matches[0])" }
    try { $parsed = [xml]$manifest } catch { Fail '만든 매니페스트가 올바른 XML이 아닙니다.' }
    $manifestPath = Join-Path $stage 'AppxManifest.xml'
    [IO.File]::WriteAllText($manifestPath, $manifest, [Text.UTF8Encoding]::new($false))

    # Resource index so the scale/targetsize logo variants resolve.
    $priConfig = Join-Path $work 'priconfig.xml'
    Invoke-Tool $makepri @('createconfig', '/cf', $priConfig, '/dq', 'lang-ko-KR', '/pv', '10.0.0', '/o') '리소스 설정 만들기' | Out-Null
    $pri = [xml](Get-Content -LiteralPath $priConfig -Raw)
    # Keep every resource in the single main package.
    foreach ($node in @($pri.SelectNodes('//packaging'))) { [void]$node.ParentNode.RemoveChild($node) }
    $pri.Save($priConfig)
    Invoke-Tool $makepri @('new', '/pr', $stage, '/cf', $priConfig, '/mn', $manifestPath, '/of', (Join-Path $stage 'resources.pri'), '/o') '리소스 색인(resources.pri) 만들기' | Out-Null
    if (!(Test-Path -LiteralPath (Join-Path $stage 'resources.pri'))) { Fail 'resources.pri가 만들어지지 않았습니다.' }

    # --- pack ---
    New-Item -ItemType Directory -Path (Split-Path $Output -Parent) -Force | Out-Null
    $packLog = Invoke-Tool $makeappx @('pack', '/d', $stage, '/p', $Output, '/h', 'SHA256') '패키지 묶기(makeappx pack)'
    if (!(Test-Path -LiteralPath $Output -PathType Leaf)) { Fail '패키지 파일이 만들어지지 않았습니다.' }

    # --- validate by unpacking ---
    $unpackLog = Invoke-Tool $makeappx @('unpack', '/p', $Output, '/d', $unpacked) '패키지 풀기(makeappx unpack)'
    foreach ($required in 'AppxManifest.xml', 'AppxBlockMap.xml', 'resources.pri', $Executable) {
        if (!(Test-Path -LiteralPath (Join-Path $unpacked $required) -PathType Leaf)) { Fail "푼 패키지에 $required 이(가) 없습니다." }
    }
    $identity = ([xml](Get-Content -LiteralPath (Join-Path $unpacked 'AppxManifest.xml') -Raw -Encoding utf8)).Package.Identity
    if ($identity.Name -cne $IdentityName -or $identity.Publisher -cne $Publisher -or $identity.Version -ne $Version -or $identity.ProcessorArchitecture -ne $architecture) {
        Fail '푼 패키지의 Identity가 입력값과 다릅니다.'
    }
    $payloadFiles = @(Get-ChildItem -LiteralPath $Payload -Recurse -File)
    foreach ($file in $payloadFiles) {
        $relative = [IO.Path]::GetRelativePath($Payload, $file.FullName)
        $copy = Join-Path $unpacked $relative
        if (!(Test-Path -LiteralPath $copy -PathType Leaf)) { Fail "푼 패키지에 앱 파일이 없습니다: $relative" }
        if ((Get-Sha $file.FullName) -ne (Get-Sha $copy)) { Fail "푼 패키지의 앱 파일 해시가 원본과 다릅니다: $relative" }
    }
    $logos = @(Get-ChildItem -LiteralPath (Join-Path $unpacked 'Assets') -Filter '*.png')
    if ($logos.Count -ne @(Get-ChildItem -LiteralPath $assets -Filter '*.png').Count) { Fail '푼 패키지의 로고 수가 원본과 다릅니다.' }
    $done = $true

    $exeHash = Get-Sha $sourceExe
    Write-Output "도구: $makeappx"
    Write-Output ($packLog | Where-Object { $_.Trim() } | Select-Object -Last 1)
    Write-Output ($unpackLog | Where-Object { $_.Trim() } | Select-Object -Last 1)
    Write-Output "검증 통과: 매니페스트·블록맵·resources.pri 있음, Identity 일치, 앱 파일 $($payloadFiles.Count)개 해시 일치, 로고 $($logos.Count)개"
    Write-Output "실행 파일 SHA-256: $exeHash (원본과 같음)"
    Write-Output "Identity: Name=$IdentityName, Publisher=$Publisher, Version=$Version, $architecture"
    Write-Output "패키지: $Output"
    Write-Output "크기: $((Get-Item -LiteralPath $Output).Length)바이트"
    Write-Output "패키지 SHA-256: $(Get-Sha $Output)"
    Write-Output '서명하지 않았습니다. 스토어에 올리면 Microsoft가 서명합니다. 이 파일은 그대로는 설치되지 않습니다.'
} finally {
    if (!$done -and (Test-Path -LiteralPath $Output)) {
        # A package that failed validation must not look like a result.
        Remove-Item -LiteralPath $Output -Force
    }
    if ($KeepWork) { Write-Output "작업 폴더를 남겼습니다: $work" }
    elseif (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
}
