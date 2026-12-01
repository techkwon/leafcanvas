[CmdletBinding()]
param([Parameter(Mandatory)][string]$Executable,[Parameter(Mandatory)][string]$InputPath,[Parameter(Mandatory)][string]$OutputPath,[ValidateSet('a4','original')][string]$Mode='a4')
# Internal host helper. Samples may reach this script only through xtask local-samples --pdf.
$ErrorActionPreference='Stop'
$collectAppTimings=$env:LEAFCANVAS_PDF_APP_PHASES -ceq '1'
$profileRoot=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$profile=Join-Path $profileRoot ('lc-pdf-'+[guid]::NewGuid().ToString('N'))
if([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($profile)).TrimEnd('\') -cne $profileRoot.TrimEnd('\')){throw '임시 경로 확인 실패'}
$app=$null
$ownerStarted=$null
function Test-ExportProfileArgument([string]$commandLine,[string]$directory) {
 # Accept only ordinary Windows arguments. Escaped or unbalanced quotes are ambiguous here.
 if(!$commandLine -or $commandLine.Contains('\"') -or $commandLine.Contains('""')){return $false}
 $arguments=[regex]::Matches($commandLine,'(?:[^\s"]+|"[^"]*")+|\S')
 $profileArgs=@(foreach($argument in $arguments){
  if(($argument.Value.Split('"').Length % 2) -eq 0){return $false}
  $value=$argument.Value.Replace('"','')
  if($value.StartsWith('--user-data-dir',[StringComparison]::OrdinalIgnoreCase)){$value}
 })
 return $profileArgs.Count -eq 1 -and $profileArgs[0] -in @("--user-data-dir=$directory","--user-data-dir=$(Join-Path $directory 'EBWebView')")
}
function Stop-ExportBrowser([int]$ownerId,[datetime]$ownerStarted,[string]$directory) {
 $filter="Name='msedgewebview2.exe' AND ParentProcessId=$ownerId"
 foreach($row in Get-CimInstance Win32_Process -Filter $filter -OperationTimeoutSec 2 -ErrorAction Stop){
  if(!$row.ExecutablePath -or !$row.CreationDate -or !(Test-ExportProfileArgument $row.CommandLine $directory)){continue}
  $process=$null
  try {
   $process=[Diagnostics.Process]::GetProcessById($row.ProcessId)
   $null=$process.Handle # Pin the identity through the final check and termination.
   $started=$process.StartTime.ToUniversalTime()
   if($started -lt $ownerStarted -or [Math]::Abs(($started-$row.CreationDate.ToUniversalTime()).TotalMilliseconds) -ge 1){continue}
   if($process.MainModule.FileName -ine $row.ExecutablePath -or [IO.Path]::GetFileName($row.ExecutablePath) -ine 'msedgewebview2.exe'){continue}
   $process.Kill()
  } catch {continue} finally {if($process){$process.Dispose()}}
 }
}
$failureStage='LC_PDF_START'
try {
 $start=[Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Executable).Path)
 $start.UseShellExecute=$false;$start.CreateNoWindow=$true
 $start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true
 $start.ArgumentList.Add('--export-pdf');$start.ArgumentList.Add((Resolve-Path -LiteralPath $InputPath).Path);$start.ArgumentList.Add([IO.Path]::GetFullPath($OutputPath))
 if($Mode -eq 'original'){$start.ArgumentList.Add('--original-size')}
 $start.Environment['WEBVIEW2_USER_DATA_FOLDER']=$profile
 $start.Environment['LC_PDF_DIAGNOSTICS']='1'
 if($collectAppTimings){$start.Environment['LC_PDF_TIMING']='1'}
 else{$null=$start.Environment.Remove('LC_PDF_TIMING')}
 $appClock=[Diagnostics.Stopwatch]::StartNew()
 $app=[Diagnostics.Process]::Start($start)
 try {$ownerStarted=$app.StartTime.ToUniversalTime()} catch {}
 $failureStage='LC_PDF_WAIT'
 $stdout=$app.StandardOutput.ReadToEndAsync();$stderr=$app.StandardError.ReadToEndAsync()
 # The app has its own 120-second watchdog. This host deadline also kills its tree.
 if(!$app.WaitForExit(150000)){$failureStage='LC_PDF_TIMEOUT';throw 'PDF 내보내기 시간 초과'}
 $appClock.Stop()
 if($app.ExitCode -ne 0){$failureStage=switch($app.ExitCode){
  41 {'LC_PDF_OPEN'} 42 {'LC_PDF_PREPARE'} 43 {'LC_PDF_NATIVE_SETUP'}
  44 {'LC_PDF_NATIVE_CALL'} 45 {'LC_PDF_NATIVE_RESULT'} 46 {'LC_PDF_DECODE'}
  47 {'LC_PDF_WRITE'} 48 {'LC_PDF_WATCHDOG'} 49 {'LC_PDF_INITIALIZE'}
  50 {'LC_PDF_CREATE'} 51 {'LC_PDF_WRITE_DATA'} 52 {'LC_PDF_SYNC'} 53 {'LC_PDF_PUBLISH'}
  default {'LC_PDF_EXIT'}
 };throw 'PDF 내보내기 실패'}
 $failureStage='LC_PDF_OUTPUT'
 if(!(Test-Path -LiteralPath $OutputPath)){throw 'PDF 출력 확인 실패'}
} catch {
 [Console]::Error.WriteLine($failureStage)
 throw
} finally {
 if($app){$ownerId=$app.Id;if(!$app.HasExited){$app.Kill($true);$app.WaitForExit()};$app.Dispose()}
 # WebView2 subprocesses can hold profile files briefly after the app exits.
 $cleanup=[Diagnostics.Stopwatch]::StartNew()
 $checkedBrowser=$false
 while((Test-Path -LiteralPath $profile) -and $cleanup.Elapsed.TotalSeconds -lt 30) {
  try {Remove-Item -LiteralPath $profile -Recurse -Force -ErrorAction Stop}
  catch {
   if(!$checkedBrowser -and $ownerStarted -and $cleanup.Elapsed.TotalSeconds -ge 5 -and $cleanup.Elapsed.TotalSeconds -lt 20){
    $checkedBrowser=$true
    try {Stop-ExportBrowser $ownerId $ownerStarted $profile} catch {}
   }
   Start-Sleep -Milliseconds 500
  }
 }
 if(Test-Path -LiteralPath $profile){
  [Console]::Error.WriteLine('LC_PDF_PROFILE')
  throw 'PDF 임시 프로필 정리 실패'
 }
 $cleanup.Stop()
}
$result=[ordered]@{exported=$true;app_ms=$appClock.Elapsed.TotalMilliseconds;profile_cleanup_ms=$cleanup.Elapsed.TotalMilliseconds}
if($collectAppTimings){
 if(!$stderr.Wait(3000)){throw '앱 PDF 단계 읽기가 시간 초과됐습니다.'}
 $marks=[ordered]@{}
 $expected=@('open_start','open_end','print_start','print_result','published','finish')
 $previous=0L
 foreach($line in $stderr.GetAwaiter().GetResult() -split '\r?\n'){
  if($line -cmatch '^LC_PDF_TIME ([a-z_]+) ([0-9]{1,12})$'){
   $name=$Matches[1];$value=[long]$Matches[2]
   if($marks.Count -ge $expected.Count -or $name -cne $expected[$marks.Count] -or $value -lt $previous -or $value -gt $result.app_ms*1000){throw '앱 PDF 단계 순서 또는 시간 오류'}
   $marks.Add($name,$value)
   $previous=$value
  }
 }
 if($marks.Count -ne $expected.Count){throw '앱 PDF 단계가 누락됐습니다.'}
 $result.app_phases_us=$marks
}
[pscustomobject]$result|ConvertTo-Json -Compress
