param([Parameter(Mandatory)][string]$Executable,[Parameter(Mandatory)][string]$InputPath)
$ErrorActionPreference='Stop'
# Only xtask local-samples supplies InputPath. Never forward app/CDP output.
$times=[Collections.Generic.List[double]]::new()
$launchTimes=[Collections.Generic.List[double]]::new()
$peaks=[Collections.Generic.List[long]]::new()
$webviewPeaks=[Collections.Generic.List[long]]::new()
$startupExit=$null
function Get-LcWebViewPeak([int]$RootId) {
    # Record descendants of this test app only. WebView2 stays outside the Rust
    # budget; sum per-process high-water marks for a conservative separate value.
    $children = @(Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name)
    $ids = [Collections.Generic.HashSet[int]]::new()
    $null = $ids.Add($RootId)
    do {
        $changed = $false
        foreach ($child in $children) {
            if ($ids.Contains([int]$child.ParentProcessId) -and $ids.Add([int]$child.ProcessId)) { $changed = $true }
        }
    } while ($changed)
    $total = [long]0
    foreach ($child in $children) {
        if ($ids.Contains([int]$child.ProcessId) -and $child.Name -eq 'msedgewebview2.exe') {
            $item = Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue
            if ($item) { $total += $item.PeakWorkingSet64 }
        }
    }
    return $total
}
try {
    foreach($iteration in 0..5){
        $profile=Join-Path ([IO.Path]::GetTempPath()) ('lc-desktop-'+[guid]::NewGuid().ToString('N'))
        $process=$null
        try {
            $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
            $listener.Start();$port=$listener.LocalEndpoint.Port;$listener.Stop()
            $start=[Diagnostics.ProcessStartInfo]::new([IO.Path]::GetFullPath($Executable))
            $start.UseShellExecute=$false;$start.WindowStyle='Hidden'
            $start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true
            $start.ArgumentList.Add([IO.Path]::GetFullPath($InputPath))
            $start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']="--remote-debugging-port=$port --remote-debugging-address=127.0.0.1"
            $start.Environment['WEBVIEW2_USER_DATA_FOLDER']=$profile
            $launchClock=[Diagnostics.Stopwatch]::StartNew()
            $launchEpoch=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
            $process=[Diagnostics.Process]::Start($start)
            $stdout=$process.StandardOutput.ReadToEndAsync();$stderr=$process.StandardError.ReadToEndAsync()
            $raw=& node "$PSScriptRoot/desktop-first-sheet.mjs" $port 2>$null
            $probeExit=$LASTEXITCODE
            $observedWallMs=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()-$launchEpoch
            $observedElapsedMs=$launchClock.Elapsed.TotalMilliseconds
            if($probeExit -ne 0){
                $process.Refresh()
                if($process.HasExited){$startupExit=$process.ExitCode}
                throw '계측 실패'
            }
            $value=$raw | ConvertFrom-Json
            if(!$value.ready -or $value.objects -le 0 -or $value.ms -le 0){throw '계측 불완전'}
            # Include image-cache activity after the first sheet; WebView2 is separate.
            Start-Sleep -Milliseconds 1000
            $process.Refresh()
            if($process.HasExited){throw '앱 조기 종료'}
            if($iteration -gt 0){
                $times.Add($value.ms);$peaks.Add($process.PeakWorkingSet64)
                $webviewPeaks.Add((Get-LcWebViewPeak $process.Id))
                # Reject implausible values if the system clock moved during the run.
                if($null -ne $value.firstSheetEpochMs -and [math]::Abs($observedWallMs-$observedElapsedMs) -le 100){
                    $elapsed=$value.firstSheetEpochMs-$launchEpoch
                    if($elapsed -ge $value.ms -and $elapsed -le $observedWallMs){$launchTimes.Add($elapsed)}
                }
            }
        } finally {
            if($process){if(!$process.HasExited){$process.Kill($true);$process.WaitForExit()};$null=$stdout.GetAwaiter().GetResult();$null=$stderr.GetAwaiter().GetResult();$process.Dispose()}
            $resolved=[IO.Path]::GetFullPath($profile)
            $temp=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
            if(!$resolved.StartsWith($temp,[StringComparison]::OrdinalIgnoreCase) -or !(Split-Path $resolved -Leaf).StartsWith('lc-desktop-')){throw '임시 경로 불일치'}
            if(Test-Path -LiteralPath $resolved){Remove-Item -LiteralPath $resolved -Recurse -Force}
        }
    }
    $median=($times | Sort-Object)[2]
    $peak=[long]($peaks | Measure-Object -Maximum).Maximum
    $pass=$median -le 1000 -and $peak -le 96MB
    $launchMedian=if($launchTimes.Count -eq $times.Count){[math]::Round(($launchTimes|Sort-Object)[2],2)}
    [pscustomobject]@{median_ms=[math]::Round($median,2);launch_to_sheet_ms=$launchMedian;peak_bytes=$peak;webview_peak_bytes=[long]($webviewPeaks|Measure-Object -Maximum).Maximum;iterations=5;pass=$pass} | ConvertTo-Json -Compress
    if(!$pass){exit 1}
} catch {
    # Fixed keys and numeric diagnostics only; never forward app/CDP exceptions.
    [pscustomobject]@{pass=$false;iterations=$times.Count;startup_exit_code=$startupExit} | ConvertTo-Json -Compress
    exit 1
}
