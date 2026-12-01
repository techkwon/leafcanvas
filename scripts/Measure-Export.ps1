param(
    [string]$Path = (Join-Path $PSScriptRoot '../fixtures/synthetic/model-skeleton.numbers'),
    [ValidateRange(1, 2147483647)][int]$Sheet = 1,
    [string]$Executable = (Join-Path $PSScriptRoot '../target/release/leafcanvas.exe')
)
$ErrorActionPreference = 'Stop'

# Resolve every existing path component, including directory junctions. Missing
# suffixes are retained so an unset/nonexistent sample root is still protected.
function Get-LcCanonicalPath([string]$Candidate) {
    $full = [IO.Path]::GetFullPath($Candidate)
    $current = [IO.Path]::GetPathRoot($full)
    foreach ($part in $full.Substring($current.Length).Split([char[]]'\/', [StringSplitOptions]::RemoveEmptyEntries)) {
        $current = Join-Path $current $part
        if (Test-Path -LiteralPath $current) {
            $item = Get-Item -LiteralPath $current -Force
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                $target = $item.ResolveLinkTarget($true)
                if ($null -eq $target) { throw '경로 연결을 확인할 수 없습니다.' }
                $current = $target.FullName
            }
        }
    }
    return [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($current))
}

function Test-LcWithin([string]$Candidate, [string]$Root) {
    return $Candidate.Equals($Root, [StringComparison]::OrdinalIgnoreCase) -or
        $Candidate.StartsWith($Root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)
}

function Resolve-LcSyntheticFixture([string]$Candidate) {
    $repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
    $absolute = [IO.Path]::GetFullPath($Candidate)
    $sampleRoots = @((Join-Path $repoRoot 'samples'))
    if (-not [string]::IsNullOrWhiteSpace($env:LEAFCANVAS_SAMPLES)) { $sampleRoots += $env:LEAFCANVAS_SAMPLES }
    # Reject direct private paths before inspecting any of their metadata.
    foreach ($root in $sampleRoots) {
        if (Test-LcWithin $absolute ([IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($root)))) {
            throw '샘플 경로에는 합성 내보내기 검사를 실행할 수 없습니다.'
        }
    }
    $allowed = Get-LcCanonicalPath (Join-Path $repoRoot 'fixtures/synthetic')
    $resolved = Get-LcCanonicalPath $absolute
    foreach ($root in $sampleRoots) {
        if (Test-LcWithin $resolved (Get-LcCanonicalPath $root)) {
            throw '샘플 경로에는 합성 내보내기 검사를 실행할 수 없습니다.'
        }
    }
    if (-not (Test-LcWithin $resolved $allowed) -or -not (Test-Path -LiteralPath $resolved -PathType Leaf)) {
        throw 'fixtures/synthetic 안의 합성 파일만 사용할 수 있습니다.'
    }
    return $resolved
}

function Read-LcExportSvg([string]$SvgPath) {
    if (-not (Test-Path -LiteralPath $SvgPath -PathType Leaf)) { throw 'SVG 출력 파일이 없습니다.' }
    $settings = [Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $reader = $null
    try {
        $reader = [Xml.XmlReader]::Create($SvgPath, $settings)
        $xml = [Xml.XmlDocument]::new()
        $xml.XmlResolver = $null
        $xml.Load($reader)
    } catch { throw 'SVG XML 파싱 실패.' }
    finally { if ($null -ne $reader) { $reader.Dispose() } }
    if ($xml.DocumentElement.LocalName -ne 'svg' -or $xml.DocumentElement.NamespaceURI -ne 'http://www.w3.org/2000/svg') {
        throw 'SVG 루트 또는 네임스페이스가 올바르지 않습니다.'
    }
    $viewBox = @($xml.DocumentElement.GetAttribute('viewBox').Trim() -split '[\s,]+' | ForEach-Object {
        $value = 0.0
        if (-not [double]::TryParse($_, [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$value) -or -not [double]::IsFinite($value)) {
            throw 'SVG viewBox에 유한한 수가 필요합니다.'
        }
        $value
    })
    if ($viewBox.Count -ne 4 -or $viewBox[2] -le 0 -or $viewBox[3] -le 0) { throw 'SVG viewBox 크기가 올바르지 않습니다.' }
    $ids = [Collections.Generic.HashSet[ulong]]::new()
    foreach ($node in $xml.SelectNodes('//*[@data-lc-id]')) {
        $id = [ulong]0
        $raw = $node.GetAttribute('data-lc-id')
        if ($node.LocalName -ne 'g' -or $node.NamespaceURI -ne 'http://www.w3.org/2000/svg' -or $raw -notmatch '^[0-9]+$' -or
            -not [ulong]::TryParse($raw, [ref]$id) -or -not $ids.Add($id)) {
            throw 'SVG 객체 래퍼 ID는 중복 없는 숫자여야 합니다.'
        }
    }
    return [pscustomobject]@{ Xml = $xml; Ids = $ids; ViewBox = $viewBox }
}

function Invoke-LcExportProcess([string]$Exe, [string[]]$Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = [IO.Path]::GetFullPath($Exe)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($arg in $Arguments) { $start.ArgumentList.Add($arg) }
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    try {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        if (-not $process.Start()) { throw '프로세스 시작 실패.' }
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(30000)) {
            $process.Kill($true)
            $process.WaitForExit()
            throw '내보내기 실행 시간 초과.'
        }
        $stdout = $output.GetAwaiter().GetResult()
        $null = $errors.GetAwaiter().GetResult()
        $watch.Stop()
        return [pscustomobject]@{ ExitCode = $process.ExitCode; Milliseconds = $watch.Elapsed.TotalMilliseconds; Output = $stdout }
    } finally { $process.Dispose() }
}

# Phase4.ps1 dot-sources the same safety, process and XML checks.
if ($MyInvocation.InvocationName -eq '.') { return }
$fixture = Resolve-LcSyntheticFixture $Path
if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { throw 'release 실행 파일이 없습니다.' }
$tempRoot = Get-LcCanonicalPath ([IO.Path]::GetTempPath())
$temp = Join-Path $tempRoot ('leafcanvas-export-' + [guid]::NewGuid().ToString('N'))
$times = [Collections.Generic.List[double]]::new()
try {
    $null = New-Item -ItemType Directory -Path $temp
    foreach ($iteration in 0..5) {
        $outDir = Join-Path $temp "run-$iteration"
        $run = Invoke-LcExportProcess $Executable @('export', $fixture, '--sheet', "$Sheet", '--format', 'svg', '--media', 'none', '-o', $outDir)
        if ($run.ExitCode -ne 0) { throw 'export 실행 실패.' }
        $files = @(Get-ChildItem -LiteralPath $outDir -File -Filter '*.svg')
        $expected = 'sheet-{0:D4}.svg' -f $Sheet
        if ($files.Count -ne 1 -or $files[0].Name -cne $expected) { throw '시트 SVG 출력 개수 또는 이름 오류.' }
        $null = Read-LcExportSvg $files[0].FullName
        if ($iteration -gt 0) { $times.Add($run.Milliseconds) }
    }
    $median = ($times | Sort-Object)[2]
    $pass = $median -le 3000
    [pscustomobject]@{ '측정횟수' = 5; '시트' = $Sheet; '중앙값ms' = [math]::Round($median, 2); '예산ms' = 3000; '통과' = $pass } | ConvertTo-Json -Compress
    if (-not $pass) { exit 1 }
} finally {
    $resolved = Get-LcCanonicalPath $temp
    if (-not (Test-LcWithin $resolved $tempRoot) -or $resolved -eq $tempRoot) { throw '임시 폴더 경계 오류.' }
    if (Test-Path -LiteralPath $resolved) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
