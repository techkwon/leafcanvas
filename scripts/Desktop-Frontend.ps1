[CmdletBinding()]
param([switch]$Dev)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$env:CARGO_BUILD_JOBS = '4'
# The shell is a separate Cargo workspace. Enforce the repository allow list
# for its Windows x64 dependency graph before linking or bundling it.
& cargo deny --manifest-path "$repo/apps/desktop/src-tauri/Cargo.toml" --config "$repo/apps/desktop/src-tauri/deny.toml" check licenses
if ($LASTEXITCODE -ne 0) { throw '데스크톱 의존성 라이선스 검증을 통과하지 못했습니다.' }
& pwsh -NoProfile -File "$repo/scripts/Generate-DesktopNotices.ps1"
if ($LASTEXITCODE -ne 0) { throw '제삼자 고지 생성에 실패했습니다.' }
# Tauri embeds its public JS bridge; desktop does not initialize WASM or require
# another npm dependency. Keep the browser build and its size checks identical.
$npm = Join-Path (Split-Path (Get-Command node).Source -Parent) 'node_modules/npm/bin/npm-cli.js'
if ($Dev) {
    & node $npm --prefix "$repo/apps/ui" run dev:desktop
    exit $LASTEXITCODE
}
# Web build first (its size and license checks), then the desktop page. The
# desktop page drops the web CSP meta tag; tauri.conf.json supplies its CSP.
& node $npm --prefix "$repo/apps/ui" run build
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& node $npm --prefix "$repo/apps/ui" run build:desktop
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$page = Get-Content -LiteralPath "$repo/apps/ui/dist-desktop/index.html" -Raw
if ($page -match 'http-equiv="Content-Security-Policy"') { throw '데스크톱 화면에 웹 CSP가 남아 있습니다.' }
exit 0
