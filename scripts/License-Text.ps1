# Shared fallback for published packages without standalone license files.
function Get-LcInlineLicense($Package,[string]$Folder,[string]$ApacheFile) {
    $stored=Join-Path $PSScriptRoot '../docs/legal/third-party'
    $sources=Join-Path $stored 'sources.json'
    if(Test-Path -LiteralPath $sources){
        $record=@(Get-Content -LiteralPath $sources -Raw|ConvertFrom-Json|Where-Object {$_.name -eq $Package.name -and $_.version -eq $Package.version})
        if($record.Count -eq 1){
            if($record[0].file -notmatch '^[a-z0-9.-]+\.txt$'){throw '고지 원문 경로 오류'}
            $path=Join-Path $stored $record[0].file
            if((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ine $record[0].sha256){throw '고지 원문 해시 불일치'}
            return "원본 출처: $($record[0].url)`n"+[IO.File]::ReadAllText($path).Replace("`r`n","`n").TrimEnd()
        }
    }
    if($Package.name -notin @('zune-core','zune-jpeg') -or $Package.license -ne 'MIT OR Apache-2.0 OR Zlib'){
        throw "라이선스 원문 누락: $($Package.name)"
    }
    $source=[IO.File]::ReadAllText((Join-Path $Folder 'src/lib.rs')).Replace("`r`n","`n")
    $notice=[regex]::Match($source,'\A/\*[\s\S]*?\*/')
    if(!$notice.Success -or $notice.Value -notmatch 'Copyright' -or $notice.Value -notmatch 'MIT, Apache License or Zlib license'){
        throw '원본 라이선스 선언 불일치'
    }
    if(!(Test-Path -LiteralPath $ApacheFile)){throw 'Apache-2.0 전문 누락'}
    return "선택 라이선스: Apache-2.0. 패키지 src/lib.rs의 원본 고지:`n"+$notice.Value+"`n"+[IO.File]::ReadAllText($ApacheFile).Replace("`r`n","`n").TrimEnd()
}
