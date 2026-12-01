param([Parameter(Mandatory)][string]$Executable,
      [Parameter(Mandatory)][string]$InputPath,
      [ValidateSet('info','export','save','move','legacy-edit')][string]$Mode)
$ErrorActionPreference='Stop'
# Private paths are supplied only by xtask local-samples --perf. Never emit child output.
. "$PSScriptRoot/Measure-Export.ps1" -Executable $Executable
if (-not ('LcPerfPeak' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LcPerfPeak {
 [StructLayout(LayoutKind.Sequential)] public struct Counters {
  public uint cb, faults;
  public UIntPtr peakWorking, working, peakPaged, paged, peakNonpaged, nonpaged, pagefile, peakPagefile;
 }
 [DllImport("psapi.dll", SetLastError=true)] static extern bool GetProcessMemoryInfo(IntPtr p, out Counters c, uint size);
 public static ulong Read(IntPtr p) {
  Counters c; if(!GetProcessMemoryInfo(p,out c,(uint)Marshal.SizeOf<Counters>())) throw new Exception();
  return c.peakWorking.ToUInt64();
 }
}
'@
}
$times=[Collections.Generic.List[double]]::new()
$launchTimes=[Collections.Generic.List[double]]::new()
$afterLaunchTimes=[Collections.Generic.List[double]]::new()
$peaks=[Collections.Generic.List[ulong]]::new()
$profileSvg=$Mode -eq 'export' -and $env:LEAFCANVAS_SVG_PHASES -eq '1'
$phaseRows=[Collections.Generic.List[object]]::new()
$phaseNames=@('package','model','render','write')
$tempRoot=Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp=Join-Path $tempRoot ('lc-perf-'+[guid]::NewGuid().ToString('N'))
try {
    $null=New-Item -ItemType Directory -Path $temp
    foreach($iteration in 0..5) {
        $start=[Diagnostics.ProcessStartInfo]::new([IO.Path]::GetFullPath($Executable))
        $start.UseShellExecute=$false; $start.CreateNoWindow=$true
        $start.RedirectStandardOutput=$true; $start.RedirectStandardError=$true
        $out=Join-Path $temp "svg-$iteration"
        $arguments=switch($Mode){
            'info' { @('info',$InputPath,'--redact','--json') }
            'export' { @('export',$InputPath,'--sheet','1','--format','svg','--media','none','-o',$out) }
            default { @('local-samples','--perf-child',$Mode,$InputPath) }
        }
        foreach($arg in $arguments){$start.ArgumentList.Add($arg)}
        $process=[Diagnostics.Process]::new();$process.StartInfo=$start
        try {
            $watch=[Diagnostics.Stopwatch]::StartNew()
            if(!$process.Start()){throw '계측 시작 실패'}
            $launchMs=$watch.Elapsed.TotalMilliseconds
            $handle=$process.Handle
            $stdout=$process.StandardOutput.ReadToEndAsync();$stderr=$process.StandardError.ReadToEndAsync()
            if(!$process.WaitForExit(30000)){$process.Kill($true);$process.WaitForExit();throw '계측 시간 초과'}
            $watch.Stop()
            $null=$stdout.GetAwaiter().GetResult();$diagnostics=$stderr.GetAwaiter().GetResult()
            if($process.ExitCode -ne 0){throw '계측 연산 실패'}
            $peak=[LcPerfPeak]::Read($handle)
            if($Mode -eq 'export'){$null=Read-LcExportSvg (Join-Path $out 'sheet-0001.svg')}
            if($profileSvg){
                $row=[ordered]@{iteration=$iteration;process_ms=[math]::Round($watch.Elapsed.TotalMilliseconds,2);launch_ms=[math]::Round($launchMs,2)}
                foreach($line in ($diagnostics -split '\r?\n')){
                    if($line -cmatch '^LC_SVG_PHASE (package|model|render|write) ([0-9]{1,8})$'){
                        $name=$Matches[1]
                        if($row.Contains($name)){throw '중복 SVG 계측값'}
                        $row[$name]=[long]$Matches[2]/1000.0
                    }
                }
                if(@($phaseNames | Where-Object {!$row.Contains($_)}).Count){throw 'SVG 단계 계측값 누락'}
                $phaseRows.Add([pscustomobject]$row)
            }
            if($iteration -gt 0){
                $times.Add($watch.Elapsed.TotalMilliseconds)
                $launchTimes.Add($launchMs)
                $afterLaunchTimes.Add($watch.Elapsed.TotalMilliseconds - $launchMs)
                $peaks.Add($peak)
            }
        } finally {$process.Dispose()}
    }
    $summary=[ordered]@{median_ms=[math]::Round(($times|Sort-Object)[2],2);peak_bytes=[ulong]($peaks|Measure-Object -Maximum).Maximum;iterations=5}
    $summary.launch_median_ms=[math]::Round(($launchTimes|Sort-Object)[2],2)
    $summary.after_launch_median_ms=[math]::Round(($afterLaunchTimes|Sort-Object)[2],2)
    if($profileSvg){$summary.phases=$phaseRows.ToArray()}
    $summary|ConvertTo-Json -Compress -Depth 4
} catch {
    # Fixed diagnostics only, including parsing errors from rendered sample XML.
    Write-Output '{"iterations":0}'
    exit 1
} finally {
    $resolved=Get-LcCanonicalPath $temp
    if(!(Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot){throw '임시 경계 오류'}
    if(Test-Path -LiteralPath $resolved){Remove-Item -LiteralPath $resolved -Recurse -Force}
}
