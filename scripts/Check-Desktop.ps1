[CmdletBinding()]
param(
    [string]$Installer,
    [string]$ArchiveTool,
    [ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ExpectedPayloadSha256
)
$ErrorActionPreference='Stop'
if($ExpectedPayloadSha256 -and !$Installer){throw '실행 파일 해시를 확인할 설치 파일이 필요합니다.'}
$repo=Split-Path $PSScriptRoot -Parent
$config=Get-Content -LiteralPath "$repo/apps/desktop/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json -AsHashtable
if($config.productName -ne 'leafcanvas' -or $config.app.windows[0].title -ne 'leafcanvas'){throw '제품 이름 또는 창 제목 불일치'}
if($config.bundle.targets.Count -ne 1 -or $config.bundle.targets[0] -ne 'nsis'){throw 'NSIS 대상 불일치'}
if($config.bundle.windows.webviewInstallMode.type -ne 'skip'){throw 'WebView2 설치·내려받기는 허용하지 않습니다.'}
if($config.bundle.createUpdaterArtifacts -ne $false){throw '업데이트 산출물은 허용하지 않습니다.'}
foreach($key in @('externalBin','fileAssociations')){if($config.bundle[$key]){throw "미승인 배포 구성: $key"}}
if(@($config.bundle.resources).Count -ne 1 -or $config.bundle.resources[0] -cne 'THIRD-PARTY-NOTICES.txt'){throw '제삼자 고지 자원 불일치'}
if($config.plugins -or $config.bundle.windows.signCommand -or $config.bundle.windows.certificateThumbprint){throw '플러그인 주소·서명 구성은 허용하지 않습니다.'}
$csp=$config.app.security.csp
if($csp -notmatch "default-src 'none'" -or $csp -notmatch "object-src 'none'" -or $csp -match 'https:|https?://(?!ipc\.localhost\b|lcmedia\.localhost\b)|\*|unsafe-eval'){throw '외부 연결 차단 CSP를 확인하세요.'}
# The web CSP meta tag would apply on top of the shell CSP and block lcmedia:/ipc:.
if($config.build.frontendDist -cne '../../ui/dist-desktop'){throw '데스크톱 화면은 dist-desktop 빌드를 써야 합니다.'}
$desktopPage="$repo/apps/ui/dist-desktop/index.html"
if((Test-Path -LiteralPath $desktopPage) -and ((Get-Content -LiteralPath $desktopPage -Raw) -match 'http-equiv="Content-Security-Policy"')){throw '데스크톱 화면에 웹 CSP가 남아 있습니다.'}
$cap=Get-Content -LiteralPath "$repo/apps/desktop/src-tauri/capabilities/main.json" -Raw | ConvertFrom-Json
if(@($cap.permissions | Where-Object {$_ -notin @('core:event:allow-listen','core:event:allow-unlisten')}).Count){throw '창 알림 이외 권한이 있습니다.'}
foreach($icon in @('icon.png','icon.ico','icon.svg')){if(!(Test-Path -LiteralPath "$repo/apps/desktop/src-tauri/icons/$icon")){throw '독자 작성 아이콘 누락'}}
Write-Output '데스크톱 설정·이름·권한·CSP 정적 검사 통과. 설치 파일 내용 검사는 별도입니다.'
if($Installer){
    $file=Get-Item -LiteralPath $Installer
    if($file.Length -gt 15000000){throw "NSIS 크기 예산 초과: $($file.Length)"}
    if(!$ArchiveTool){$ArchiveTool=(Get-Command 7z -ErrorAction Stop).Source}
    $listing=@(& $ArchiveTool l -slt -- $file.FullName)
    if($LASTEXITCODE -ne 0){throw '설치 파일 내용 목록을 읽지 못했습니다.'}
    $separator=[Array]::IndexOf($listing,'----------')
    if($separator -lt 0){throw '설치 파일 목록 형식을 해석하지 못했습니다.'}
    $paths=@($listing[($separator+1)..($listing.Count-1)] | Where-Object {$_ -match '^Path = '} | ForEach-Object {$_.Substring(7)})
    if(!$paths.Count -or !($paths | Where-Object {$_ -match '(^|[\\/])leafcanvas\.exe$'})){throw '제품 실행 파일 누락'}
    foreach($path in $paths){
        # NSIS extracts its own installer helper plugins, then removes them.
        # No other application, runtime bootstrapper or data package is allowed.
        if($path -match '^\$PLUGINSDIR[\\/](nsDialogs|System|UserInfo|ApplicationID|nsis_tauri_utils|StartMenu)\.dll$'){continue}
        if($path -ceq '$PLUGINSDIR\modern-wizard.bmp'){continue}
        if($path -match '(^|[\\/])(leafcanvas\.exe|uninstall\.exe|icon\.(ico|png)|THIRD-PARTY-NOTICES\.txt)$'){continue}
        throw "허용되지 않은 설치 항목: $path"
    }
    if('THIRD-PARTY-NOTICES.txt' -cnotin $paths){throw '설치 파일의 제삼자 고지 누락'}
    $temp=Join-Path ([IO.Path]::GetTempPath()) ('lc-notice-'+[guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $temp | Out-Null
    $notice=Join-Path $temp 'THIRD-PARTY-NOTICES.txt'
    $binary=Join-Path $temp 'leafcanvas.exe'
    try {
        & $ArchiveTool x $file.FullName "-o$temp" 'THIRD-PARTY-NOTICES.txt' -y *> $null
        if($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $notice)){throw '설치 고지 추출 실패'}
        if((Get-FileHash -LiteralPath $notice).Hash -cne (Get-FileHash -LiteralPath "$repo/apps/desktop/src-tauri/THIRD-PARTY-NOTICES.txt").Hash){throw '설치 고지 내용 불일치'}
        & $ArchiveTool x $file.FullName "-o$temp" 'leafcanvas.exe' -y *> $null
        if($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $binary)){throw '설치 실행 파일 추출 실패'}
        if($ExpectedPayloadSha256 -and (Get-FileHash -LiteralPath $binary).Hash -ne $ExpectedPayloadSha256){
            throw '설치 실행 파일 SHA-256이 검증 기록과 다릅니다.'
        }
        # NSIS patches the one Tauri bundle-type marker (UNK -> NSS).
        # Verify all bytes against that exact expected build transformation.
        & node "$PSScriptRoot/check-bundle-binary.mjs" "$repo/apps/desktop/src-tauri/target/release/leafcanvas.exe" $binary *> $null
        if($LASTEXITCODE -ne 0){throw '설치 파일이 현재 NSIS 빌드와 다릅니다.'}
    } finally {
        if(Test-Path -LiteralPath $binary){Remove-Item -LiteralPath $binary -Force}
        if(Test-Path -LiteralPath $notice){Remove-Item -LiteralPath $notice -Force}
        Remove-Item -LiteralPath $temp -Force
    }
    Write-Output "NSIS 크기·내용·고지 해시 검사 통과: $($file.Length)바이트, $($paths.Count)항목"
}
