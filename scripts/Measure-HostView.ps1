param([ValidateSet('web','startup')][string]$Mode,[string]$InputPath,[string]$Executable)
$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
. "$PSScriptRoot/Measure-Export.ps1" -Executable $Executable
$tempRoot=Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp=Join-Path $tempRoot ('lc-hostperf-'+[guid]::NewGuid().ToString('N'))
$times=[Collections.Generic.List[double]]::new();$server=$null
$webPhases=$Mode -eq 'web' -and $env:LEAFCANVAS_WEB_PHASES -in @('1','blob')
$blobFailureStep=$null
$phaseRows=[Collections.Generic.List[object]]::new()
if($webPhases){
 $phasePath=Join-Path $repo 'target/phase18-web-phases.json'
 [IO.File]::WriteAllText($phasePath,"[]`n",[Text.UTF8Encoding]::new($false))
 $phaseKeys=@('open_request_ms','open_reply_ms','open_elapsed_ms','unsupported_request_ms','unsupported_reply_ms','unsupported_elapsed_ms','sheetSvg_request_ms','sheetSvg_reply_ms','sheetSvg_elapsed_ms','objects_request_ms','objects_reply_ms','objects_elapsed_ms','first_sheet_ms','last_sheet_reply_ms','last_sheet_reply_to_first_sheet_ms')
 if($env:LEAFCANVAS_WEB_PHASES -eq 'blob'){
    $phaseKeys+=@('blob_reads','blob_bytes','blob_read_ms','blob_adjacent_reads','blob_block_reads')
 }
}
function Free-Port {
    $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
    try{$listener.Start();return $listener.LocalEndpoint.Port}finally{$listener.Stop()}
}
try{
 $null=New-Item -ItemType Directory -Path $temp
 if($Mode -eq 'web'){
    $browser=if($env:LEAFCANVAS_BROWSER_EXE){$env:LEAFCANVAS_BROWSER_EXE}else{"${env:ProgramFiles(x86)}/Microsoft/Edge/Application/msedge.exe"}
    if(!(Test-Path -LiteralPath $browser)){throw '브라우저 실행 파일 누락'}
    $webPort=Free-Port
    $start=[Diagnostics.ProcessStartInfo]::new((Get-Command node).Source)
    $start.UseShellExecute=$false;$start.CreateNoWindow=$true
    foreach($arg in @("$repo/apps/ui/node_modules/vite/bin/vite.js",'preview','--host','127.0.0.1','--port',"$webPort",'--strictPort')){$start.ArgumentList.Add($arg)}
    $start.WorkingDirectory="$repo/apps/ui";$start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true
    $server=[Diagnostics.Process]::Start($start)
    $serverOut=$server.StandardOutput.ReadToEndAsync();$serverErr=$server.StandardError.ReadToEndAsync()
    $ready=$false
    foreach($attempt in 1..100){try{$response=Invoke-WebRequest "http://127.0.0.1:$webPort/" -TimeoutSec 1;if($response.StatusCode -eq 200){$ready=$true;break}}catch{};Start-Sleep -Milliseconds 100}
    if(!$ready){throw '로컬 웹 서버 시작 실패'}
 }
 foreach($iteration in 0..5){
    # Desktop startup reuses one WebView2 profile, as a returning user does: the
    # warm-up run creates it. Web keeps a fresh browser profile per run.
    $profile=if($Mode -eq 'startup'){Join-Path $temp 'profile'}else{Join-Path $temp "profile-$iteration"};$port=Free-Port;$process=$null
    try{
        $start=[Diagnostics.ProcessStartInfo]::new($(if($Mode -eq 'web'){$browser}else{[IO.Path]::GetFullPath($Executable)}))
        $start.UseShellExecute=$false;$start.WindowStyle='Hidden';$start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true
        if($Mode -eq 'web'){
            foreach($arg in @('--headless=new',"--remote-debugging-port=$port",'--remote-debugging-address=127.0.0.1',"--user-data-dir=$profile",'--no-first-run','--disable-background-networking',"http://127.0.0.1:$webPort/")){$start.ArgumentList.Add($arg)}
        }else{
            $start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']="--remote-debugging-port=$port --remote-debugging-address=127.0.0.1"
            $start.Environment['WEBVIEW2_USER_DATA_FOLDER']=$profile
        }
        $watch=[Diagnostics.Stopwatch]::StartNew();$process=[Diagnostics.Process]::Start($start)
        $stdout=$process.StandardOutput.ReadToEndAsync();$stderr=$process.StandardError.ReadToEndAsync()
        $raw=& node "$PSScriptRoot/first-paint.mjs" $port $Mode $InputPath 2>$null
        $watch.Stop()
        if($LASTEXITCODE -ne 0){
            if($webPhases -and $env:LEAFCANVAS_WEB_PHASES -eq 'blob' -and $raw -match '^\{"blob_failure_step":([1-5])\}$'){
                $blobFailureStep=[int]$Matches[1]
            }
            throw '화면 계측 실패'
        }
        $value=$raw|ConvertFrom-Json
        $ms=if($Mode -eq 'web'){$value.ms}elseif($value.ready){$watch.Elapsed.TotalMilliseconds}else{$null}
        if($null -eq $ms -or $ms -le 0){throw '측정값 누락'}
        if($webPhases){
            if(!$value.phases -or @($value.phases.PSObject.Properties).Count -ne $phaseKeys.Count){throw '웹 단계 계측 누락'}
            $row=[ordered]@{iteration=$iteration;warmup=[int]($iteration -eq 0);ms=[double]$ms}
            foreach($key in $phaseKeys){
                $number=$value.phases.$key
                if(($number -isnot [long] -and $number -isnot [int] -and $number -isnot [double] -and $number -isnot [decimal]) -or ![double]::IsFinite([double]$number) -or $number -lt 0){throw '웹 단계 계측 숫자 오류'}
                $row[$key]=[double]$number
            }
            $phaseRows.Add([pscustomobject]$row)
        }
        if($iteration -gt 0){$times.Add($ms)}
    }finally{if($process){if(!$process.HasExited){$process.Kill($true);$process.WaitForExit()};$process.Dispose()}}
 }
 if($webPhases){[IO.File]::WriteAllText($phasePath,($phaseRows.ToArray()|ConvertTo-Json -Depth 3),[Text.UTF8Encoding]::new($false))}
 [pscustomobject]@{median_ms=[math]::Round(($times|Sort-Object)[2],2);iterations=5}|ConvertTo-Json -Compress
}catch{
 if($blobFailureStep){[pscustomobject]@{iterations=0;blob_failure_step=$blobFailureStep}|ConvertTo-Json -Compress}
 else{Write-Output '{"iterations":0}'}
 exit 1
}
finally{
 if($server){if(!$server.HasExited){$server.Kill($true);$server.WaitForExit()};$server.Dispose()}
 $resolved=Get-LcCanonicalPath $temp
 if(!(Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot){throw '임시 경계 오류'}
 if(Test-Path -LiteralPath $resolved){Remove-Item -LiteralPath $resolved -Recurse -Force}
}
