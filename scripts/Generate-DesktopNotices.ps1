[CmdletBinding()]
param([switch]$Check)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot/License-Text.ps1"
$env:CARGO_BUILD_JOBS = '4'
$manifest = "$repo/apps/desktop/src-tauri/Cargo.toml"
$raw = & cargo metadata --manifest-path $manifest --locked --offline --filter-platform x86_64-pc-windows-msvc --format-version 1
if ($LASTEXITCODE -ne 0) { throw '잠금 의존성 그래프를 읽지 못했습니다.' }
$metadata = $raw | ConvertFrom-Json
# Metadata includes packages for other platforms: walk only resolved Windows edges.
$nodes = @{}
foreach ($entry in $metadata.resolve.nodes) { $nodes[$entry.id] = $entry }
$reachable = [Collections.Generic.HashSet[string]]::new()
$pending = [Collections.Generic.Stack[string]]::new()
$pending.Push($metadata.resolve.root)
while ($pending.Count) {
    $id = $pending.Pop()
    if ($reachable.Add($id)) { foreach ($dep in $nodes[$id].deps) { $pending.Push($dep.pkg) } }
}
$packages = @($metadata.packages | Where-Object { $reachable.Contains($_.id) -and ($_.source -or $_.name -eq 'tauri-utils') })
$forbidden = @('cssparser','cssparser-macros','dtoa-short','selectors','target-lexicon','dom_query')
if ($packages | Where-Object { $_.name -in $forbidden -or ($_.name -eq 'option-ext' -and $_.source) }) { throw '금지된 원본 의존성이 Windows 그래프에 남아 있습니다.' }
$lines = [Collections.Generic.List[string]]::new()
$lines.Add('leafcanvas: Copyright (c) 2026 techkwon. MIT OR Apache-2.0.')
$lines.Add('제삼자 소프트웨어 고지 — Windows x64 잠금 그래프(빌드 의존성 포함)')
$lines.Add('각 라이선스는 해당 구성 요소에만 적용됩니다. tauri-utils는 HTML 연결부를 자체 구현으로 교체한 수정본입니다.')
foreach ($package in @($packages | Sort-Object name,version)) {
    if (($package.source -and $package.source -notlike 'registry+*') -or !$package.license) { throw '해석되지 않은 의존성 출처 또는 라이선스입니다.' }
    $lines.Add('')
    $lines.Add("$($package.name) $($package.version) | $($package.license)")
    $lines.Add("소스: https://crates.io/crates/$($package.name)/$($package.version)")
    if ($package.name -eq 'tauri-utils') { $lines.Add('수정: leafcanvas 자체 HTML DOM/CSP 연결부; dom_query/kuchiki 제거. 자체 변경분은 MIT OR Apache-2.0. 원본 고지는 아래 유지.') }
    $folder = Split-Path $package.manifest_path -Parent
    $files = @(Get-ChildItem -LiteralPath $folder -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE)([._-]|$)' | Sort-Object Name)
    if (!$files.Count) {
        $lines.Add((Get-LcInlineLicense $package $folder "$repo/apps/desktop/vendor/tauri-utils/LICENSE_APACHE-2.0"))
    }
    foreach ($file in $files) {
        $lines.Add("--- $($file.Name) ---")
        $lines.Add([IO.File]::ReadAllText($file.FullName).Replace("`r`n","`n").TrimEnd())
    }
    # The app ships the PDF character maps of this package; they carry their own terms.
    $maps = Join-Path $folder 'cmaps/LICENSE'
    if (Test-Path -LiteralPath $maps) {
        $lines.Add('--- cmaps/LICENSE ---')
        $lines.Add([IO.File]::ReadAllText($maps).Replace("`r`n","`n").TrimEnd())
    }
}
# The same installer contains the UI runtime dependencies (not npm build tools).
$npm = Get-Content -LiteralPath "$repo/apps/ui/package-lock.json" -Raw | ConvertFrom-Json -AsHashtable
$uiCount = 0
$uiKeys = [Collections.Generic.HashSet[string]]::new()
$uiPending = [Collections.Generic.Queue[string]]::new()
foreach ($name in $npm.packages[''].dependencies.Keys) { $uiPending.Enqueue("node_modules/$name") }
while ($uiPending.Count) {
    $key = $uiPending.Dequeue()
    if (!$uiKeys.Add($key)) { continue }
    $package = $npm.packages[$key]
    if (!$package) { throw 'UI 잠금 그래프 의존성 누락' }
    foreach ($name in $package.dependencies.Keys) {
        $nested = "$key/node_modules/$name"
        $uiPending.Enqueue($(if ($npm.packages.ContainsKey($nested)) { $nested } else { "node_modules/$name" }))
    }
}
# pdfjs's optional Node-only native canvas is not imported by the browser build.
foreach ($key in @($uiKeys | Sort-Object)) {
    $package = $npm.packages[$key]
    $folder = Join-Path "$repo/apps/ui" $key
    if (!(Test-Path -LiteralPath $folder)) { throw 'UI 런타임 의존성 고지를 읽지 못했습니다.' }
    $uiCount++
    $lines.Add('')
    $lines.Add("npm $key $($package.version) | $($package.license)")
    $lines.Add("소스: $($package.resolved)")
    $files = @(Get-ChildItem -LiteralPath $folder -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE)([._-]|$)' | Sort-Object Name)
    if (!$files.Count) { throw "UI 라이선스 원문 누락: $key" }
    foreach ($file in $files) {
        $lines.Add("--- $($file.Name) ---")
        $lines.Add([IO.File]::ReadAllText($file.FullName).Replace("`r`n","`n").TrimEnd())
    }
    # The app ships the PDF character maps of this package; they carry their own terms.
    $maps = Join-Path $folder 'cmaps/LICENSE'
    if (Test-Path -LiteralPath $maps) {
        $lines.Add('--- cmaps/LICENSE ---')
        $lines.Add([IO.File]::ReadAllText($maps).Replace("`r`n","`n").TrimEnd())
    }
}
$content = ($lines -join "`n") + "`n"
$path = "$repo/apps/desktop/src-tauri/THIRD-PARTY-NOTICES.txt"
if ($Check) {
    if (!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $content) { throw '제삼자 고지가 잠금 그래프와 다릅니다.' }
} else { [IO.File]::WriteAllText($path,$content,[Text.UTF8Encoding]::new($false)) }
Write-Output "제삼자 고지 검증 완료: Rust $($packages.Count)개, UI $uiCount 개"
