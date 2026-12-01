param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
# The target document is opened only by the always-redacted info command.
# Retain the process handle so the native peak counter is available after exit.
if (-not ('LcPeakCounter' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LcPeakCounter {
    [StructLayout(LayoutKind.Sequential)]
    public struct Counters {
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
$exe = Join-Path $PSScriptRoot '../target/release/leafcanvas.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw 'release 실행 파일이 없습니다.' }
$times = [Collections.Generic.List[double]]::new()
$peaks = [Collections.Generic.List[ulong]]::new()
foreach ($iteration in 0..5) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = [IO.Path]::GetFullPath($exe)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($arg in @('info', $Path, '--redact', '--json')) { $start.ArgumentList.Add($arg) }
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    try {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        if (-not $process.Start()) { throw '프로세스 시작 실패' }
        $handle = $process.Handle
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $watch.Stop()
        if ($process.ExitCode -ne 0) { throw 'info 실행 실패' }
        $null = $output.GetAwaiter().GetResult() | ConvertFrom-Json
        $null = $errors.GetAwaiter().GetResult()
        $peak = [LcPeakCounter]::Read($handle)
        if ($iteration -gt 0) { $times.Add($watch.Elapsed.TotalMilliseconds); $peaks.Add($peak) }
    } finally { $process.Dispose() }
}
$median = ($times | Sort-Object)[2]
$peakBytes = ($peaks | Measure-Object -Maximum).Maximum
# Phase18 applies the user's approved plan §7-2 decision 10.
$pass = $median -le 3000 -and $peakBytes -le 40MB
[pscustomobject]@{ '중앙값ms'=[math]::Round($median,2); '최대작업집합바이트'=$peakBytes; '측정횟수'=5; '예산ms'=3000; '통과'=$pass } | ConvertTo-Json -Compress
if (-not $pass) { exit 1 }
