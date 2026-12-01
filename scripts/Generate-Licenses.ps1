[CmdletBinding()]
param([switch]$Check)
$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot/License-Text.ps1"
$env:CARGO_BUILD_JOBS='4'
# cargo-about is an optional build-time tool, never a product dependency.
# Installation can fail offline. The deterministic local generator remains usable.
$savedCargoHome=$env:CARGO_HOME
try {
    if(Test-Path "$repo/target/desktop-cargo-home"){$env:CARGO_HOME="$repo/target/desktop-cargo-home"}
    & pwsh -NoProfile -File "$PSScriptRoot/Generate-DesktopNotices.ps1" -Check
    if($LASTEXITCODE -ne 0){throw 'Windows 고지를 먼저 갱신해야 합니다.'}
} finally {$env:CARGO_HOME=$savedCargoHome}
$raw=& cargo metadata --manifest-path "$repo/Cargo.toml" --locked --offline --format-version 1
if($LASTEXITCODE -ne 0){throw '코어 잠금 그래프를 읽지 못했습니다.'}
$metadata=$raw|ConvertFrom-Json
$lines=[Collections.Generic.List[string]]::new()
$lines.Add('# leafcanvas 제삼자 라이선스 고지')
$lines.Add('')
$lines.Add('leafcanvas 및 자체 변경분: Copyright (c) 2026 techkwon. MIT OR Apache-2.0. 아래 라이선스는 해당 제삼자 구성 요소에 적용됩니다.')
$lines.Add('로컬 Cargo.lock 및 Windows x64 잠금 그래프(빌드 의존성 포함), 웹 런타임의 원문 고지입니다. 글꼴은 배포하지 않습니다.')
$lines.Add('이 파일은 cargo run -p xtask -- licenses로 생성합니다. cargo-about 설치 실패 시에도 로컬 원문 생성기를 사용합니다.')
$lines.Add('')
$lines.Add('## Windows 앱 및 웹 런타임')
$lines.Add('')
$lines.Add([IO.File]::ReadAllText("$repo/apps/desktop/src-tauri/THIRD-PARTY-NOTICES.txt").Replace("`r`n","`n").TrimEnd())
$lines.Add('')
$lines.Add('## CLI · WASM · 코어 및 검증 도구')
$count=0
foreach($package in @($metadata.packages|Where-Object source|Sort-Object name,version)) {
    if($package.source -notlike 'registry+*' -or !$package.license){throw '출처 또는 라이선스가 없는 의존성'}
    $count++
    $lines.Add('')
    $lines.Add("### $($package.name) $($package.version) — $($package.license)")
    $folder=Split-Path $package.manifest_path -Parent
    $files=@(Get-ChildItem -LiteralPath $folder -File|Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE)([._-]|$)'|Sort-Object Name)
    if($package.license_file){
        $declared=Join-Path $folder $package.license_file
        if(!(Test-Path -LiteralPath $declared -PathType Leaf)){throw '선언된 라이선스 원문 누락'}
        $files=@($files)+@(Get-Item -LiteralPath $declared)
    }
    $files=@($files|Sort-Object FullName -Unique)
    if(!$files.Count){
        $lines.Add((Get-LcInlineLicense $package $folder "$repo/apps/desktop/vendor/tauri-utils/LICENSE_APACHE-2.0"))
        continue
    }
    foreach($file in $files){
        $lines.Add("--- $($file.Name) ---")
        $lines.Add([IO.File]::ReadAllText($file.FullName).Replace("`r`n","`n").TrimEnd())
    }
}
$content=($lines -join "`n")+"`n"
$path=Join-Path $repo 'THIRD_PARTY_LICENSES.md'
if($Check){
    if(!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $content){throw '제삼자 고지가 현재 잠금 그래프와 다릅니다.'}
}else{[IO.File]::WriteAllText($path,$content,[Text.UTF8Encoding]::new($false))}
Write-Output "통합 라이선스 고지 검사 통과: 코어 그래프 $count 개 + Windows/UI 고지"
