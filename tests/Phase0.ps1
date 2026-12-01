# Synthetic regression checks only; never reads samples.
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$temp = Join-Path $repo ('target/phase0-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp -Force | Out-Null
$checks = 0
function Assert([bool]$Condition, [string]$Label) {
    if (!$Condition) { throw "실패: $Label" }
    $script:checks++
}
try {
    $packages = Join-Path $temp 'packages'
    New-Item -ItemType Directory $packages | Out-Null
    $kinds = @{
        '01-iwa' = @('Index/Document.iwa', 'Index/한글.iwa')
        '02-xml' = @('index.xml')
        '03-bundle' = @('Index.zip')
        '04-unknown' = @('unknown')
    }
    foreach ($name in $kinds.Keys) {
        $zip = [IO.Compression.ZipFile]::Open((Join-Path $packages "$name.numbers"), [IO.Compression.ZipArchiveMode]::Create, [Text.Encoding]::UTF8)
        try { foreach ($entry in $kinds[$name]) { $null = $zip.CreateEntry($entry) } }
        finally { $zip.Dispose() }
    }
    [IO.File]::WriteAllText((Join-Path $packages '00-corrupt.numbers'), 'PRIVATE-MARKER')
    $rows = @(& (Join-Path $repo 'scripts/Inspect-Package.ps1') -Root $packages)
    Assert ($rows.Count -eq 5) '손상 파일 뒤에도 계속 검사'
    Assert (($rows | Where-Object File -eq '01-iwa.numbers').IWA -eq 2) 'UTF-8 이름과 IWA 개수'
    foreach ($expected in @('iwa', 'legacy-xml', 'legacy-bundle', 'unknown')) {
        Assert (@($rows | Where-Object Format -eq $expected).Count -ge 1) "형식 감지 $expected"
    }
    Assert (($rows | ConvertTo-Json -Compress) -notmatch 'PRIVATE-MARKER') '내용 가림'
    $empty = Join-Path $temp 'empty'
    New-Item -ItemType Directory $empty | Out-Null
    $null = & pwsh -NoProfile -File (Join-Path $repo 'scripts/Inspect-Package.ps1') -Root $empty 2>&1
    Assert ($LASTEXITCODE -eq 1) '파일 없음 종료 코드'

    $sandbox = Join-Path $temp 'repo'
    New-Item -ItemType Directory (Join-Path $sandbox 'scripts') -Force | Out-Null
    Copy-Item (Join-Path $repo 'scripts/Check-Hygiene.ps1') (Join-Path $sandbox 'scripts')
    Push-Location $sandbox
    try {
        $null = & git init --quiet
        if ($LASTEXITCODE -ne 0) { throw '검사용 저장소 초기화 실패' }
        function Check-Hygiene([int]$Expected, [string]$Label) {
            $null = & pwsh -NoProfile -File scripts/Check-Hygiene.ps1 2>&1
            Assert ($LASTEXITCODE -eq $Expected) $Label
        }
        Check-Hygiene 0 '빈 저장소 허용'
        foreach ($path in @('bad.proto', 'bad_pb2.py', 'bad.pb.cc', 'bad.pb.h', 'bad.ttf', 'bad.otf', 'bad.numbers', 'samples/private.txt')) {
            $parent = Split-Path $path -Parent
            if ($parent) { New-Item -ItemType Directory $parent -Force | Out-Null }
            [IO.File]::WriteAllText((Join-Path $sandbox $path), '')
            $null = & git add -- $path
            if ($LASTEXITCODE -ne 0) { throw '검사 파일 추적 실패' }
            Check-Hygiene 1 "금지 파일 거부 $path"
            $null = & git rm -f --quiet -- $path
        }
        New-Item -ItemType Directory fixtures -Force | Out-Null
        [IO.File]::WriteAllText((Join-Path $sandbox 'fixtures/own.numbers'), '')
        $null = & git add -- fixtures/own.numbers
        Check-Hygiene 0 '합성 fixture 허용'
        foreach ($word in @('Numbers', 'IWORK', 'apple', 'keynote', 'pages', 'icloud', '넘버스')) {
            [IO.File]::WriteAllText((Join-Path $sandbox 'Cargo.toml'), "[package]`nname = '$word-tool'`n")
            Check-Hygiene 1 "크레이트 금지 이름 거부 $word"
        }
        Remove-Item -LiteralPath Cargo.toml
        [IO.File]::WriteAllText((Join-Path $sandbox 'package.json'), '{"name":"lc-ui","productName":"APPLE"}')
        Check-Hygiene 1 '제품 이름 거부'
        Remove-Item -LiteralPath package.json
        [IO.File]::WriteAllText((Join-Path $sandbox 'tauri.conf.json'), '{"identifier":"dev.icloud.lc","app":{"windows":[{"title":"pages"}]}}')
        Check-Hygiene 1 '창 제목과 식별자 거부'
        [IO.File]::WriteAllText((Join-Path $sandbox 'tauri.conf.json'), '{')
        Check-Hygiene 1 '깨진 JSON 거부'
    } finally { Pop-Location }
    Write-Output "Phase 0 합성 검사 $checks 개 통과."
} finally {
    $resolved = [IO.Path]::GetFullPath($temp)
    $boundary = [IO.Path]::GetFullPath((Join-Path $repo 'target')) + [IO.Path]::DirectorySeparatorChar
    if (!$resolved.StartsWith($boundary, [StringComparison]::OrdinalIgnoreCase)) { throw '검사 폴더 경계 오류' }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
