[CmdletBinding()]
param(
    # Built web app folder (vite build output with base './').
    [string]$Dist,
    # Zip to create. Never overwritten.
    [string]$Output,
    # Store version (1-4 dot-separated integers). Defaults to the desktop app version.
    [string]$Version
)
# Packs the browser extension (Manifest V3) with the web app inside it.
# Layout of the zip: manifest.json, background.js, _locales/, icons/ at the
# root and the web app under app/ (its asset paths are relative).
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$repo = Split-Path $PSScriptRoot -Parent
$source = Join-Path $repo 'apps/extension'
$maxBytes = 20MB
$allowed = @('.html', '.js', '.mjs', '.css', '.wasm', '.json', '.png', '.webp', '.bcmap', '.md', '.txt')
$expectedCsp = "script-src 'self' 'wasm-unsafe-eval'; object-src 'self'"

function Fail([string]$Message) { throw "확장 묶기 실패: $Message" }

function Get-ExtensionVersion {
    $conf = Join-Path $repo 'apps/desktop/src-tauri/tauri.conf.json'
    $raw = (Get-Content -LiteralPath $conf -Raw -Encoding utf8 | ConvertFrom-Json).version
    if (-not $raw) { Fail "tauri.conf.json에 version이 없습니다." }
    # Drop semver pre-release/build parts; extensions accept 1-4 dot-separated integers.
    $core = ($raw -split '[-+]')[0]
    $parts = $core -split '\.'
    if ($parts.Count -lt 1 -or $parts.Count -gt 4) { Fail "버전 '$raw'을(를) 확장 버전으로 바꿀 수 없습니다." }
    foreach ($part in $parts) {
        if ($part -notmatch '^(0|[1-9][0-9]{0,4})$' -or [int]$part -gt 65535) {
            Fail "버전 '$raw'의 '$part'은(는) 확장 버전 숫자(0~65535)가 아닙니다."
        }
    }
    if (-not ($parts | Where-Object { [int]$_ -ne 0 })) { Fail "버전이 모두 0일 수 없습니다: '$raw'" }
    return ($parts -join '.')
}

function Get-PngSize([string]$Path) {
    $bytes = [IO.File]::ReadAllBytes($Path)
    $signature = [byte[]](0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
    if ($bytes.Length -lt 24 -or (Compare-Object $bytes[0..7] $signature)) { Fail "PNG가 아닙니다: $Path" }
    $width = ([int]$bytes[16] -shl 24) -bor ([int]$bytes[17] -shl 16) -bor ([int]$bytes[18] -shl 8) -bor $bytes[19]
    $height = ([int]$bytes[20] -shl 24) -bor ([int]$bytes[21] -shl 16) -bor ([int]$bytes[22] -shl 8) -bor $bytes[23]
    return @($width, $height)
}

function Resolve-Message($Messages, [string]$Value) {
    if ($Value -notmatch '^__MSG_(\w+)__$') { return $Value }
    $key = $Matches[1]
    if (-not $Messages.ContainsKey($key) -or -not $Messages[$key].message) { return $null }
    return [string]$Messages[$key].message
}

try {
    if (-not $Dist) { $Dist = Join-Path $repo 'apps/ui/dist' }
    if (-not (Test-Path -LiteralPath $Dist -PathType Container)) { Fail "웹 빌드 폴더가 없습니다: $Dist" }
    $Dist = (Resolve-Path -LiteralPath $Dist).Path
    if (-not (Test-Path -LiteralPath (Join-Path $Dist 'index.html') -PathType Leaf)) { Fail "웹 빌드 폴더에 index.html이 없습니다: $Dist" }
    foreach ($name in 'manifest.json', 'background.js', '_locales', 'icons') {
        if (-not (Test-Path -LiteralPath (Join-Path $source $name))) { Fail "apps/extension에 $name 이(가) 없습니다." }
    }

    $version = if ($Version) { if ($Version -notmatch '^(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){0,3}$') { Fail "버전 '$Version'은(는) 확장 버전 형식이 아닙니다." }; $Version } else { Get-ExtensionVersion }
    if (-not $Output) { $Output = Join-Path $repo "target/extension/leafcanvas-extension-$version.zip" }
    $Output = [IO.Path]::GetFullPath($Output, (Get-Location).Path)
    if (Test-Path -LiteralPath $Output) { Fail "결과 파일이 이미 있습니다. 덮어쓰지 않습니다: $Output" }
    if ([IO.Path]::GetExtension($Output) -ne '.zip') { Fail "결과 파일 이름은 .zip으로 끝나야 합니다: $Output" }

    # Extension code must not reach the network (the product promises none).
    $worker = Get-Content -LiteralPath (Join-Path $source 'background.js') -Raw -Encoding utf8
    if ($worker -match '\b(fetch|XMLHttpRequest|WebSocket|sendBeacon|EventSource)\b') { Fail 'background.js에 네트워크 API가 있습니다.' }

    # The app page must keep working from a sub-folder: no root-absolute or remote references.
    $html = Get-Content -LiteralPath (Join-Path $Dist 'index.html') -Raw -Encoding utf8
    if ($html -match '(?i)\b(src|href)\s*=\s*"(/|https?:|//)') { Fail 'index.html에 절대 경로나 외부 주소 참조가 있습니다. base ''./'' 웹 빌드를 쓰세요.' }
    if ($html -match '(?i)<style[\s>]|\sstyle\s*=|<script(?![^>]*\bsrc=)[^>]*>') { Fail 'index.html에 인라인 스크립트·스타일이 있습니다. 확장 CSP에서 막힙니다.' }
    if ($html -notmatch '<meta http-equiv="Content-Security-Policy"') { Fail 'index.html에 웹 CSP 메타 태그가 없습니다. 예상한 웹 빌드가 아닙니다.' }

    # Stage.
    $stage = Join-Path $repo "target/extension-stage-$([guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Path $stage | Out-Null
    foreach ($name in 'manifest.json', 'background.js') { Copy-Item -LiteralPath (Join-Path $source $name) -Destination $stage }
    foreach ($name in '_locales', 'icons') { Copy-Item -LiteralPath (Join-Path $source $name) -Destination $stage -Recurse }
    $app = Join-Path $stage 'app'
    New-Item -ItemType Directory -Path $app | Out-Null
    # Skip Vite's build manifest folder (.vite/); the extension does not need it.
    foreach ($item in Get-ChildItem -LiteralPath $Dist -Force) {
        if ($item.Name -eq '.vite') { continue }
        Copy-Item -LiteralPath $item.FullName -Destination $app -Recurse
    }

    # Manifest: valid JSON, required keys, version from the desktop app.
    $manifestPath = Join-Path $stage 'manifest.json'
    try { $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable }
    catch { Fail "manifest.json이 올바른 JSON이 아닙니다: $($_.Exception.Message)" }
    if ($manifest['manifest_version'] -ne 3) { Fail 'manifest_version이 3이 아닙니다.' }
    foreach ($key in 'name', 'version', 'description', 'default_locale', 'icons', 'action', 'background', 'content_security_policy') {
        if (-not $manifest.ContainsKey($key)) { Fail "manifest.json에 '$key'가 없습니다." }
    }
    foreach ($key in 'permissions', 'optional_permissions', 'host_permissions', 'optional_host_permissions', 'content_scripts', 'externally_connectable', 'web_accessible_resources') {
        if ($manifest.ContainsKey($key)) { Fail "manifest.json에 '$key'가 있습니다. v1은 권한 없이 배포합니다." }
    }
    if ($manifest['content_security_policy']['extension_pages'] -ne $expectedCsp) { Fail "extension_pages CSP가 예상과 다릅니다: $expectedCsp" }
    if ($manifest['version'] -ne $version) {
        Write-Output "manifest.json 버전 $($manifest['version']) → $version (tauri.conf.json 기준, 묶음에만 반영)"
    }
    $manifest['version'] = $version
    [IO.File]::WriteAllText($manifestPath, ($manifest | ConvertTo-Json -Depth 10) + "`n", [Text.UTF8Encoding]::new($false))

    $serviceWorker = $manifest['background']['service_worker']
    if (-not $serviceWorker -or -not (Test-Path -LiteralPath (Join-Path $stage $serviceWorker) -PathType Leaf)) { Fail "서비스 워커 파일이 없습니다: $serviceWorker" }
    if (-not (Test-Path -LiteralPath (Join-Path $stage 'app/index.html') -PathType Leaf)) { Fail '묶음에 app/index.html이 없습니다.' }
    foreach ($entry in $manifest['icons'].GetEnumerator()) {
        $iconPath = Join-Path $stage $entry.Value
        if (-not (Test-Path -LiteralPath $iconPath -PathType Leaf)) { Fail "아이콘이 없습니다: $($entry.Value)" }
        $size = Get-PngSize $iconPath
        if ($size[0] -ne [int]$entry.Key -or $size[1] -ne [int]$entry.Key) { Fail "아이콘 크기가 다릅니다: $($entry.Value) ($($size[0])x$($size[1]))" }
    }
    if (-not $manifest['icons'].ContainsKey('128')) { Fail '스토어에 필요한 128px 아이콘이 없습니다.' }

    # Locales: every __MSG_ reference resolves in every locale; store length limits.
    $locales = @(Get-ChildItem -LiteralPath (Join-Path $stage '_locales') -Directory)
    if (-not ($locales.Name -contains $manifest['default_locale'])) { Fail "기본 언어 '$($manifest['default_locale'])'의 messages.json이 없습니다." }
    foreach ($locale in $locales) {
        $messagesPath = Join-Path $locale.FullName 'messages.json'
        try { $messages = Get-Content -LiteralPath $messagesPath -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable }
        catch { Fail "$($locale.Name)/messages.json이 올바른 JSON이 아닙니다." }
        $name = Resolve-Message $messages $manifest['name']
        $description = Resolve-Message $messages $manifest['description']
        $title = Resolve-Message $messages $manifest['action']['default_title']
        if (-not $name -or -not $description -or -not $title) { Fail "$($locale.Name) 언어에 없는 메시지가 있습니다." }
        if ($name.Length -gt 75) { Fail "$($locale.Name) 이름이 75자를 넘습니다." }
        if ($description.Length -gt 132) { Fail "$($locale.Name) 설명이 132자를 넘습니다($($description.Length)자)." }
        if ($name -match '(?i)apple|numbers|pages|keynote|icloud') { Fail "$($locale.Name) 이름에 다른 회사의 제품 이름이 있습니다." }
    }

    # Tree: allow-listed types only, no source maps, no hidden or reserved names, size limit.
    $files = @(Get-ChildItem -LiteralPath $stage -Recurse -File -Force)
    $total = 0L
    foreach ($file in $files) {
        $relative = [IO.Path]::GetRelativePath($stage, $file.FullName).Replace('\', '/')
        $extension = [IO.Path]::GetExtension($file.Name).ToLowerInvariant()
        if ($extension -notin $allowed) { Fail "허용하지 않는 파일 형식입니다: $relative" }
        if ($file.Name -match '\.map$') { Fail "소스 맵은 넣지 않습니다: $relative" }
        foreach ($segment in $relative.Split('/')) {
            if ($segment.StartsWith('.')) { Fail "숨김 파일·폴더는 넣지 않습니다: $relative" }
            if ($segment.StartsWith('_') -and $relative -notmatch '^_locales/[A-Za-z_]+/messages\.json$') { Fail "밑줄로 시작하는 이름은 브라우저가 거부합니다: $relative" }
        }
        if ($extension -in '.js', '.mjs', '.css') {
            if ((Get-Content -LiteralPath $file.FullName -Raw -Encoding utf8) -match 'sourceMappingURL=') { Fail "소스 맵 참조가 있습니다: $relative" }
        }
        $total += $file.Length
    }
    if ($total -ge $maxBytes) { Fail "묶음이 너무 큽니다: $total 바이트(한도 $maxBytes)" }

    # Zip: sorted entries, forward slashes, fixed timestamps, manifest.json at the root.
    New-Item -ItemType Directory -Path (Split-Path $Output -Parent) -Force | Out-Null
    $stamp = [DateTimeOffset]::new(2026, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
    $stream = [IO.FileStream]::new($Output, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
        try {
            $names = [string[]]@($files | ForEach-Object { [IO.Path]::GetRelativePath($stage, $_.FullName).Replace('\', '/') })
            [Array]::Sort($names, [StringComparer]::Ordinal)
            foreach ($relative in $names) {
                $file = Get-Item -LiteralPath (Join-Path $stage $relative)
                $level = if ([IO.Path]::GetExtension($file.Name) -in '.png', '.webp') { [IO.Compression.CompressionLevel]::NoCompression } else { [IO.Compression.CompressionLevel]::Optimal }
                $entry = $zip.CreateEntry($relative, $level)
                $entry.LastWriteTime = $stamp
                $writer = $entry.Open()
                try { $reader = [IO.File]::OpenRead($file.FullName); try { $reader.CopyTo($writer) } finally { $reader.Dispose() } }
                finally { $writer.Dispose() }
            }
        } finally { $zip.Dispose() }
    } catch {
        $stream.Dispose()
        Remove-Item -LiteralPath $Output -Force -ErrorAction SilentlyContinue
        throw
    } finally { $stream.Dispose() }

    $check = [IO.Compression.ZipFile]::OpenRead($Output)
    try {
        if (-not ($check.Entries | Where-Object FullName -eq 'manifest.json')) { Fail 'zip 맨 위에 manifest.json이 없습니다.' }
        if ($check.Entries | Where-Object { $_.FullName.Contains('\') }) { Fail 'zip 항목 이름에 역슬래시가 있습니다.' }
        $entryCount = $check.Entries.Count
    } finally { $check.Dispose() }

    $zipSize = (Get-Item -LiteralPath $Output).Length
    $hash = (Get-FileHash -LiteralPath $Output -Algorithm SHA256).Hash
    Write-Output "확장 버전: $version"
    Write-Output "펼친 폴더: $stage"
    Write-Output "파일 $($files.Count)개, 펼친 크기 $total 바이트, zip 항목 ${entryCount}개"
    Write-Output "zip: $Output"
    Write-Output "크기: $zipSize 바이트"
    Write-Output "SHA-256: $hash"
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
