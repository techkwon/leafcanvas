[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repo = Split-Path $PSScriptRoot -Parent
Push-Location $repo
try {
    $paths = @(& git -c core.quotepath=false ls-files --cached --others --exclude-standard)
    if ($LASTEXITCODE -ne 0) { throw '작업 파일 목록을 읽지 못했습니다.' }
    $paths = @($paths | Sort-Object -Unique)
    # Check candidate names before reading any worktree contents. Do not print
    # filenames from forbidden paths, which may contain private information.
    $restricted = @($paths | Where-Object {
        $_ -match '^(samples|tools/research)/' -or
        $_ -match '(\.proto|_pb2\.py|\.pb\.cc|\.pb\.h|\.(ttf|otf|ttc|woff2?|eot))$' -or
        ($_ -match '\.(numbers|pages|key)(\.zip)?$' -and $_ -notmatch '^fixtures/synthetic/')
    })
    if ($restricted.Count) { throw "금지된 배포 후보 경로 $($restricted.Count)개. 샘플·연구 파일 또는 금지 확장자를 확인하세요." }
    $violations = [Collections.Generic.List[string]]::new()
    $forbidden = '(?i)numbers|iwork|apple|keynote|pages|icloud|넘버스'
    foreach ($path in $paths) {
        if ($path -match '(^|/)(samples|target|node_modules|dist|\.git)/') { continue }
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { continue }
        $leaf = Split-Path $path -Leaf
        if ($path -match '^apps/ui/src/.*\.(ts|tsx|js|jsx)$') {
            $source = Get-Content -LiteralPath $path -Raw -Encoding utf8
            # Static modules are imported by Vite; application code never calls network APIs.
            if ($source -match '\b(fetch|XMLHttpRequest|WebSocket|sendBeacon)\b') {
                $violations.Add("제품 네트워크 API 금지: $path")
            }
        }
        if ($leaf -notin @('Cargo.toml', 'package.json', 'tauri.conf.json')) { continue }
        $text = Get-Content -LiteralPath $path -Raw -Encoding utf8
        if ($leaf -eq 'Cargo.toml') {
            # Match package, library and binary names, including inline TOML tables.
            $pattern = '(?m)(?:^|[\s{,])(?:name|"name"|''name'')\s*=\s*(?:"(?<value>[^"\r\n]*)"|''(?<value>[^''\r\n]*)'')'
            foreach ($match in [regex]::Matches($text, $pattern)) {
                if ($match.Groups['value'].Value -match $forbidden) { $violations.Add("금지된 이름: $path") }
            }
        } else {
            try { $json = ConvertFrom-Json -InputObject $text -AsHashtable }
            catch { throw "JSON 매니페스트를 해석하지 못했습니다: $path" }
            if ($leaf -eq 'package.json') {
                foreach ($section in @('dependencies','devDependencies','optionalDependencies','peerDependencies')) {
                    if (!$json.ContainsKey($section)) { continue }
                    foreach ($dependency in $json[$section].Keys) {
                        if ($dependency -match '(?i)analytics|telemetry|admob|adsense|doubleclick|mixpanel|amplitude|posthog|segment|sentry|firebase|appcenter|crashlytics') {
                            $violations.Add("광고·추적·보고 패키지 금지: $path ($dependency)")
                        }
                    }
                }
            }
            function Test-Names($node, [string[]]$keys) {
                if ($node -is [Collections.IDictionary]) {
                    foreach ($key in $node.Keys) {
                        if ($key -in $keys -and $node[$key] -is [string] -and $node[$key] -match $forbidden) {
                            $violations.Add("금지된 이름: $path ($key)")
                        }
                        Test-Names $node[$key] $keys
                    }
                } elseif ($node -is [array]) {
                    foreach ($item in $node) { Test-Names $item $keys }
                }
            }
            $keys = if ($leaf -eq 'package.json') { @('name', 'productName') } else { @('title', 'identifier') }
            Test-Names $json $keys
        }
    }
    if ($violations.Count -gt 0) {
        foreach ($item in ($violations | Sort-Object -Unique)) { [Console]::Error.WriteLine($item) }
        exit 1
    }
    Write-Output '저장소 위생 검사 통과.'
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
} finally {
    Pop-Location
}
