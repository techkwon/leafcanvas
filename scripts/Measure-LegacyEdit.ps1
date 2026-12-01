param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
# Invoked by xtask local-samples. The child is the same privacy-preserving runner.
if (-not ('LcSavePeakCounter' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LcSavePeakCounter {
    [StructLayout(LayoutKind.Sequential)] public struct Counters {
        public uint cb, faults;
        public UIntPtr peakWorking, working, peakPaged, paged, peakNonpaged, nonpaged, pagefile, peakPagefile;
    }
    [DllImport("psapi.dll", SetLastError=true)]
    public static extern bool GetProcessMemoryInfo(IntPtr process, out Counters counters, uint size);
    public static ulong Read(IntPtr process) {
        Counters c;
        if (!GetProcessMemoryInfo(process, out c, (uint)Marshal.SizeOf<Counters>()))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return c.peakWorking.ToUInt64();
    }
}
'@
}
$times = [Collections.Generic.List[double]]::new()
$peaks = [Collections.Generic.List[ulong]]::new()
foreach ($iteration in 0..5) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = [IO.Path]::GetFullPath($Executable)
    $start.ArgumentList.Add('local-samples')
    $start.Environment['LEAFCANVAS_LEGACY_BENCHMARK_CHILD'] = '1'
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    try {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        if (-not $process.Start()) { throw '저장 측정 프로세스 시작 실패' }
        $handle = $process.Handle
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $watch.Stop()
        # Never forward child output (including errors).
        $null = $output.GetAwaiter().GetResult()
        $null = $errors.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw '저장 측정 자식 실행 실패' }
        $peak = [LcSavePeakCounter]::Read($handle)
        if ($iteration -gt 0) { $times.Add($watch.Elapsed.TotalMilliseconds); $peaks.Add($peak) }
    } finally { $process.Dispose() }
}
$median = ($times | Sort-Object)[2]
$peakBytes = [ulong](($peaks | Measure-Object -Maximum).Maximum)
$pass = $median -le 1500
[pscustomobject]@{ '중앙값ms'=[math]::Round($median,2); '최대작업집합바이트'=$peakBytes; '측정횟수'=5; '통과'=$pass } | ConvertTo-Json -Compress
if (-not $pass) { exit 1 }
