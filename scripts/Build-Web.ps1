[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
Push-Location $repo
try {
    $env:CARGO_BUILD_JOBS='4'
    $env:RUSTUP_TOOLCHAIN='stable'
    $local=Join-Path $repo 'target/tools/bin/wasm-bindgen.exe'
    $bindgen=if(Test-Path $local){$local}else{(Get-Command wasm-bindgen -ErrorAction Stop).Source}
    $version=& $bindgen --version
    if($LASTEXITCODE -ne 0 -or $version -ne 'wasm-bindgen 0.2.105'){throw 'wasm-bindgen 0.2.105가 필요합니다.'}
    & cargo build --release --target wasm32-unknown-unknown -p lc-wasm -p lc-codecs
    if($LASTEXITCODE -ne 0){throw 'WASM 빌드 실패'}
    foreach($module in @(@('lc_wasm','core'),@('lc_codecs','codecs'))) {
        $output="apps/ui/generated/$($module[1])"
        New-Item -ItemType Directory -Force $output | Out-Null
        & $bindgen "target/wasm32-unknown-unknown/release/$($module[0]).wasm" --target web --out-dir $output
        if($LASTEXITCODE -ne 0){throw 'WASM 바인딩 생성 실패'}
    }
    Write-Output '코어·코덱 WASM 빌드 완료.'
} finally {Pop-Location}
