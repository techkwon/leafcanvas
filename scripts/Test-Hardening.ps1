$ErrorActionPreference='Stop'
$repo=Split-Path $PSScriptRoot -Parent
$env:CARGO_BUILD_JOBS='4'
'{"pass":false,"status":"검사 중"}'|Set-Content -LiteralPath "$repo/target/phase18-hardening.json" -Encoding utf8
# Compile first: the measured process contains only the authored hostile cases.
$raw=& cargo test --manifest-path "$repo/Cargo.toml" -p xtask --no-run --message-format=json 2>$null
if($LASTEXITCODE -ne 0){throw '손상 입력 검사 빌드 실패'}
$artifacts=@($raw|ForEach-Object {try{$_|ConvertFrom-Json}catch{}}|Where-Object {$_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable})
if($artifacts.Count -ne 1){throw '손상 입력 검사 실행 파일 선택 실패'}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LcHardeningPeak {
 [StructLayout(LayoutKind.Sequential)] public struct Counters { public uint cb, faults; public UIntPtr peak, working, peakPaged, paged, peakNonpaged, nonpaged, pagefile, peakPagefile; }
 [DllImport("psapi.dll")] static extern bool GetProcessMemoryInfo(IntPtr p,out Counters c,uint size);
 public static ulong Read(IntPtr p) { Counters c;if(!GetProcessMemoryInfo(p,out c,(uint)Marshal.SizeOf<Counters>()))throw new Exception();return c.peak.ToUInt64(); }
}
'@
$start=[Diagnostics.ProcessStartInfo]::new($artifacts[0].executable)
$start.UseShellExecute=$false;$start.CreateNoWindow=$true;$start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true
$start.ArgumentList.Add('hardening::');$start.ArgumentList.Add('--test-threads=1')
$process=[Diagnostics.Process]::new();$process.StartInfo=$start
try{
 $watch=[Diagnostics.Stopwatch]::StartNew()
 if(!$process.Start()){throw '손상 입력 검사 실행 실패'}
 $handle=$process.Handle;$stdout=$process.StandardOutput.ReadToEndAsync();$stderr=$process.StandardError.ReadToEndAsync()
 while(!$process.WaitForExit(50)){
    $process.Refresh()
    if($watch.Elapsed.TotalSeconds -gt 30 -or $process.PeakWorkingSet64 -gt 256MB){$process.Kill($true);$process.WaitForExit();throw '손상 입력 검사 시간·메모리 상한 초과'}
 }
 $watch.Stop();$output=$stdout.GetAwaiter().GetResult();$null=$stderr.GetAwaiter().GetResult()
 $peak=[LcHardeningPeak]::Read($handle)
 if($process.ExitCode -ne 0 -or $output -notmatch '7 passed; 0 failed' -or $peak -gt 256MB -or $watch.Elapsed.TotalSeconds -gt 30){throw '손상 입력 검사 실패 또는 자원 상한 초과'}
 [pscustomobject]@{tests=7;milliseconds=[math]::Round($watch.Elapsed.TotalMilliseconds,2);peak_bytes=$peak;limit_bytes=268435456;limit_ms=30000;pass=$true}|ConvertTo-Json|Set-Content "$repo/target/phase18-hardening.json" -Encoding utf8
 Write-Output "손상 입력 7개 검사 통과: 최대 작업 집합 $peak 바이트, $([math]::Round($watch.Elapsed.TotalMilliseconds,2))ms. 한 프로세스 상한 256MiB·30초."
}finally{if(!$process.HasExited){$process.Kill($true);$process.WaitForExit()};$process.Dispose()}
