[CmdletBinding()]
param([string]$Root = (Join-Path $PSScriptRoot '..\samples'))
$ErrorActionPreference = 'Stop'
try {
    $files = @(Get-ChildItem -LiteralPath $Root -File -Recurse -Filter '*.numbers' | Sort-Object FullName)
} catch {
    $files = @()
}
if (!$files.Count) {
    [Console]::Error.WriteLine('검사할 파일이 없습니다.')
    exit 1
}
foreach ($file in $files) {
    $format = 'unknown'
    $iwa = 0
    $sha = $null
    $archive = $null
    $stream = $null
    try {
        $sha = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.Substring(0, 12)
        $stream = [IO.File]::OpenRead($file.FullName)
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Read, $false, [Text.Encoding]::UTF8)
        $names = @($archive.Entries | ForEach-Object { $_.FullName })
        $iwa = @($names | Where-Object { $_.EndsWith('.iwa', [StringComparison]::OrdinalIgnoreCase) }).Count
        if ($names -ccontains 'Index/Document.iwa') { $format = 'iwa' }
        elseif ($names -ccontains 'index.xml') { $format = 'legacy-xml' }
        elseif ($names -ccontains 'Index.zip') { $format = 'legacy-bundle' }
    } catch {
        # Never emit exception text or entry names from private documents.
        $format = 'unknown'
        $iwa = 0
    } finally {
        if ($null -ne $archive) { $archive.Dispose() }
        if ($null -ne $stream) { $stream.Dispose() }
    }
    [pscustomobject]@{ File = $file.Name; Bytes = $file.Length; Format = $format; IWA = $iwa; SHA256 = $sha }
}
