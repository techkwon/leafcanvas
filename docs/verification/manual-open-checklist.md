# 학습지 편집 및 저장본 수동 확인

## 필수 기능 검사

승인된 샘플 환경에서 `cargo run --release -p xtask -- local-samples --functional`을 실행하면 필수 학습지 10개의 C1–C8과 다른 문서의 기존 기능 검사를 수행한다. 통과하면 실행기·CLI 해시와 결과를 `target/phase18-functional.json`에 기록한다. 이 결과의 `performance_checked` 값은 `false`다. 기본 `local-samples`의 엄격 검사와 공식 성능 측정은 기존 절차를 따른다.

## 필수 학습지 10개 (C10·C11)

시험한 Windows 설치 파일을 기준으로 결과를 기록한다. [필수 학습지 표](required-10.md)의 SHA-256 앞 12자리로 대상 파일을 확인한다. 최신 후보 `03AF325FF884`의 수동 검증 묶음은 아래에 있다. 이전 아이콘 개선 후보 `19B10D42DAE0`의 양식도 자체 해시 폴더에 보관한다.

설치 파일 `55438B6A44E2`의 로컬 수동 검증 묶음은 `target/manual-verification/55438B6A44E20C73C67D1B2E74098F98F401455592673725FA6EA3846B402AC8/leafcanvas-manual-kit-55438B6A44E2.zip`이다. 압축을 풀고 `시작하기.md`를 연다. 묶음에는 해당 설치 파일, 두 점검표와 빈 결과 양식, Keynote에서 원본을 만들 때 쓸 시험 PNG, 파일별 SHA-256 목록이 있다. 필수 학습지와 Apple 앱에서 작성한 원본은 각 기기에서 준비한다.

구형 XML 변경을 포함한 통합 후보 `7208BE8A1645`에도 같은 자료를 준비했다. `target/manual-verification/7208BE8A1645B15C0BD141475328B1D2313BC121216EA63E3FC6AF62DD26E316/leafcanvas-manual-kit-7208BE8A1645.zip`의 SHA-256은 `A807595B19D5240D96179B21D3E17012205FD3C1DF69D902B0BD61B5C7A2AEC0`이며, 압축 안의 8개 파일을 대조했다. 수동 결과는 시험에 사용한 설치 파일과 함께 기록한다.

미디어·인쇄 로드 변경을 포함한 후보 `05E7C8C82DED`의 자료는 `target/manual-verification/05E7C8C82DED52BD42BB13713B84540171CB857CDCCE061CDB0BB0C3511D32F0/leafcanvas-manual-kit-05E7C8C82DED.zip`에 있다. ZIP SHA-256은 `AFA534AF7AE47770D109CC8808BB8274DA41B14949B6DE12C5E8E22BB09C28E2`이며, 압축 안의 8개 파일을 대조했다.

초기 파일 선택의 키보드 초점을 고친 후보 `F243E20F0E58`의 자료는 `target/manual-verification/F243E20F0E588E9D347DEE371661A953E13993AB133E93FA37FF3C5B8A9643D1/leafcanvas-manual-kit-F243E20F0E58.zip`에 있다. ZIP SHA-256은 `A6EC6A24B90E2F89FE2A3525947F451A9D700416C1280FC6F26E7A775A124B10`이며, 압축 안의 8개 파일을 대조했다.

편집 시험 안내 후보 `C11C11F88DE7`의 점검표와 결과 양식은 `target/manual-verification/C11C11F88DE7765E66001492A13EADBFF36B9BEA1F29819DC2EF5526ACC0E6B1/`에 있다. iCloud에서 재열기한 시험 사본과 바이트가 같은 Pages·Keynote 사례 5건을 반영했다. 실제 학습지 C10·C11은 각각 10건 대기다.

초기 파일 선택 준비 표시 후보 `D74DE5F59E12`의 자료는 `target/manual-verification/D74DE5F59E1298BAD4B9B1ACBE8D797F50D33E9141B4E1BAAC48D4B1387A4386/`에 있다. 이 설치본의 Pages 저장본도 iCloud 확인본과 바이트가 같고, 기존 Keynote 네 사례를 포함해 iCloud 검증은 5/5다. 실제 학습지 C10·C11은 아직 각각 10건 대기다.

파일 교체 확인창 개선 후보 `E62C8902D284`의 [수동 검증 묶음](../../target/manual-verification/E62C8902D284BC97CD802C508C6D09B92368591D98F665B01FACEF4011EA299E/leafcanvas-manual-kit-E62C8902D284.zip)에는 Windows 설치 파일, 점검표, 빈 실제 학습지 결과 양식, 합성 iCloud 5/5 결과, 시험 PNG, 시작 안내와 해시 목록이 있다. ZIP SHA-256은 `2A081872C90D04BB41C2661304DA1D7F6B58E1F67B58ED7AC8BCADB3FEB195B7`이고, 압축 안의 8개 파일을 각각 대조했다. 실제 학습지 C10·C11은 각각 10건 대기다.

문서 저장 단축키 후보 `F8CC8A3FEB8A`의 [수동 검증 묶음](../../target/manual-verification/F8CC8A3FEB8A40451281EF00E84873386471E2B20F85FA116E04206CAF3C8B42/leafcanvas-manual-kit-F8CC8A3FEB8A.zip)에 같은 구성의 자료를 담았다. ZIP SHA-256은 `9EA2B54A74C36C294A418DFDE221EC4B1B4D1BF2F8780580AA2E22648DDE0152`이며 8개 파일을 모두 대조했다. 합성 iCloud 기록은 5/5, 실제 학습지 C10·C11은 각각 10건 대기다.

자동 PDF 개선 후보 `03AF325FF884`의 [수동 검증 묶음](../../target/manual-verification/03AF325FF884B1DACAF13C1B8BD903083B36E1A2FE19953630DAA442CE35F609/leafcanvas-manual-kit-03AF325FF884.zip)을 준비했다. ZIP SHA-256은 `99BFD544AD1CE47382CAD442044E38F818430FB1CA744180034DA1CEE655284D`이며 8개 파일을 대조했다. 합성 iCloud 기록은 5/5, 실제 학습지 C10·C11은 각각 10건 대기다.

첫 시트 표시 복구 후보 `4C396DB2313A`도 설치 파일 해시별 결과 양식을 준비했다. 이 후보에서 저장한 Pages 합성 사본은 기존 iCloud 확인본과 바이트가 일치했다. C10과 C11은 각각 10건 대기다.

편집 뒤 화면 복구 후보 `FDC47B61A6A1`의 해시별 결과 양식을 준비했다. 이 후보의 Windows Pages 사본도 기존 iCloud 확인본과 일치했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

글 저장소 개선 후보 `E087AA0E4A6B`의 [수동 검증 묶음](../../target/manual-verification/E087AA0E4A6B645215C5DEB1F8812F3A11569C3E1BA82369C6415B1655916A50/leafcanvas-manual-kit-E087AA0E4A6B.zip)에 설치 파일, 학습지와 Apple 앱 점검표·결과 양식, 합성 PNG, iCloud 확인 안내, 해시 목록을 담았다. ZIP SHA-256은 `14F02D3F7764BD316709ABCB377935CCE8F61C1F614F690781762647038D8039`이며 8개 파일을 각각 대조했다. 이 후보의 Pages 합성 사본은 기존 iCloud 확인본과 일치했고 실제 학습지 C10과 C11은 각각 10건 대기다.

미반영 입력 보호 후보 `974A3EE008AA`의 [최신 수동 검증 묶음](../../target/manual-verification/974A3EE008AA2327570EBB799823E631477F2ACEE863A9E8175C273C766309BC/leafcanvas-manual-kit-974A3EE008AA.zip)도 같은 구성으로 준비했다. ZIP SHA-256은 `B01AAC3ED5885F499C1C3BB93B304FC32864D9A8534E5517995582FF59D2DD3A`이며 8개 파일을 대조했다. Windows에서 편집한 Pages 합성 사본은 기존 iCloud 확인본과 일치했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

자동 PDF 출력 보호 후보 `C396CB83C3BC`의 [수동 검증 묶음](../../target/manual-verification/C396CB83C3BCDE196222E10A6B0D08160C50FE54987A0B39DDE67FE4437B4ED7/leafcanvas-manual-kit-C396CB83C3BC.zip)을 준비했다. ZIP SHA-256은 `833926FE193DC2C233BF5A5EAC6AA68DB2ABB08B14155B2BC0F1B61459E1F62E`이며 8개 파일을 대조했다. Windows Pages 사본은 기존 iCloud 확인본과 일치했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

편집본 확장자 보호 후보 `FE4AE21FB25D`의 [수동 검증 묶음](../../target/manual-verification/FE4AE21FB25D65042AB56AC2F2E0ED7154675F2311C02FF8721577D90527A3CC/leafcanvas-manual-kit-FE4AE21FB25D.zip)을 준비했다. ZIP SHA-256은 `86B77E86676E35B9B0F2749220EC3B61FF1BA515196984928583BA2B1FA911ED`이며 8개 파일을 대조했다. Windows Pages 사본도 기존 iCloud 확인본과 일치했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

웹 원본 위치 보호 후보 `1824C6CDD6D3`의 [수동 검증 묶음](../../target/manual-verification/1824C6CDD6D327BF547CAEA6A240BC56ED9129296CE6E4D47BC63A3CF6A1E275/leafcanvas-manual-kit-1824C6CDD6D3.zip)을 준비했다. ZIP SHA-256은 `3C7CF35C115B6B3F1DD0834914F4F7D090ADB63AC59CABC7D7ACDAC7CB5F2ACB`이며 8개 파일을 대조했다. Windows Pages 사본은 기존 iCloud 확인본과 일치했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

Windows PDF 저장 취소 후보 `A8BE4CF14973`의 [수동 검증 묶음](../../target/manual-verification/A8BE4CF1497382CD829A3D1588F8FCF3A106377FC2AFEA3E5B628EAB82C785AD/leafcanvas-manual-kit-A8BE4CF14973.zip)을 준비했다. ZIP SHA-256은 `B4F8016F4AA31FEA366CEA363644456214A697EBAF995A6BBAE23BF0CC814593`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

Windows 시작 지연 안내 후보 `E4FEBA909FBC`의 [수동 검증 묶음](../../target/manual-verification/E4FEBA909FBC8DA6E3F8B81C71E0B3FD297296A049F8A1A0698EC772E311C500/leafcanvas-manual-kit-E4FEBA909FBC.zip)을 준비했다. ZIP SHA-256은 `3DADA60F0144D1A41278F99C5131B34505CC2F0E0D760CF81607F13F83E32696`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

Windows 그림 위치 후보 `C76110865845`의 [수동 검증 묶음](../../target/manual-verification/C76110865845F14EC36C8380BE793242E2291CDE511C01F213513207F2C06CBB/leafcanvas-manual-kit-C76110865845.zip)을 준비했다. ZIP SHA-256은 `C1A788FD62E482DF71AB9E704F91EF901A9AC51555874B99A1D07E1E6053A5E7`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

변경하지 않은 입력의 기록을 보존하는 후보 `9B2C051292D2`의 [수동 검증 묶음](../../target/manual-verification/9B2C051292D28B45263D57DA7FF33EAA216E1AA474B9C2FFA31CD8F28E31945E/leafcanvas-manual-kit-9B2C051292D2.zip)을 준비했다. ZIP SHA-256은 `47A1DCE90F2C8D1DF5E0EFFDBCC9D162FB2DE765F47700870F6B2C203B3945C0`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

그림 표시 제한을 안내하는 후보 `66C05757FAB9`의 [수동 검증 묶음](../../target/manual-verification/66C05757FAB9A32CEB828BA7F6EE11EEF7E3F49F3698B934EFC026843D7BFB2B/leafcanvas-manual-kit-66C05757FAB9.zip)을 준비했다. ZIP SHA-256은 `89ACC02ACDEF84DEF9C54702324355E6791EE7E7E7031B9FF01DB73D1E89783B`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

수식 결과를 저장값으로 표시하는 후보 `16BB691FE221`의 [수동 검증 묶음](../../target/manual-verification/16BB691FE22136B80D9DF9ED2EAA16582796E8C17144B2B2819FDD28155DE6CD/leafcanvas-manual-kit-16BB691FE221.zip)을 준비했다. C11에 수식과 계산 결과를 확인하는 항목을 넣었다. ZIP SHA-256은 `BCEDB88B7B029FC24F89E97CE2F46F3B5C875AD5B6E0278E3D722C5FE8AB0E6E`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

브라우저 편집본 저장을 별도 다운로드로 통일한 후보 `61466008697F`의 [수동 검증 묶음](../../target/manual-verification/61466008697FFF594DAA1FC6E5535ED8F02A9FBFC943F0D264B16187C5CF3270/leafcanvas-manual-kit-61466008697F.zip)을 준비했다. ZIP SHA-256은 `5DD5EDB2F56D111490C4F81A25FEB74FB07AB411D78F64B080D947CE7880DD60`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

Windows 저장 대상의 변경 감지를 개선한 후보 `FA5145F19867`의 [수동 검증 묶음](../../target/manual-verification/FA5145F198676939BBD1E29E9DF2AB309A48F16441D22E55E1623D823177DE63/leafcanvas-manual-kit-FA5145F19867.zip)을 준비했다. ZIP SHA-256은 `0359104497CC2680B032FD382CAE5A2138E08FD09C99CBAB48678C911487B36A`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

Windows 인쇄용 PDF 그림을 두 장씩 준비하는 후보 `3BB9819DF8E2`의 [수동 검증 묶음](../../target/manual-verification/3BB9819DF8E22D62960C302A8BC0A2EA67A2DB92879F3FBC0C4427246E5BF626/leafcanvas-manual-kit-3BB9819DF8E2.zip)을 준비했다. ZIP SHA-256은 `9EAD40C8CA5BF3E145F63D9C246245F78A88B5CC449B504A72B8C9BACA8799BC`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

Windows 그림 드롭의 시트 전환을 보호하는 후보 `C27F72472716`의 [수동 검증 묶음](../../target/manual-verification/C27F72472716D3B117A48741CBA127FB4B78474A54B3C19572601B1C4B131488/leafcanvas-manual-kit-C27F72472716.zip)을 준비했다. ZIP SHA-256은 `44D2C159BB1D681BE5C1250746DC12C3D325D0ACFA4AE83CEB0EBE8DE0BACDC7`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

셀 입력 안내 후보 `B681408467BC`의 [수동 검증 묶음](../../target/manual-verification/B681408467BCAC6E6F8292A13C26645CFC5F22A60B0BEEB5AE62B2A7F69A5ADE/leafcanvas-manual-kit-B681408467BC.zip)을 준비했다. ZIP SHA-256은 `4C3B04363EB5B993B35265A62D20E488FA9A1622B40A1348AA1812468BFDCB2D`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

셀 키보드 초점 후보 `F2D97910BEFB`의 [수동 검증 묶음](../../target/manual-verification/F2D97910BEFB211B0AE04B055D1158FB8A75D716B89CE78CECBB2E3F926AB06B/leafcanvas-manual-kit-F2D97910BEFB.zip)을 준비했다. ZIP SHA-256은 `FDFC8AA8E6382DB7F88C1A9499BF3162A3C2FE8DD065C81231938BB40D99C9B0`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

한 바이트 정수 읽기 변경을 포함한 후보 `31EB0E0A5A1B`의 [수동 검증 묶음](../../target/manual-verification/31EB0E0A5A1BF74D55C5E1BF9F13357D211BA4BD2224EC281FEA64D2AA043297/leafcanvas-manual-kit-31EB0E0A5A1B.zip)을 준비했다. ZIP SHA-256은 `4D0081418EE286E569F8F392F5DB2C3EAA4D6388D85FBFA6432F796042211FB9`이며 8개 파일을 대조했다. 실제 학습지 C10과 C11은 각각 10건 대기다.

보관한 후보를 시험한 경우 `$installerPath`에 실제 사용한 설치 파일 경로를 넣는다. 준비 명령이 표시하는 해시별 폴더에 점검 결과 JSON을 저장하면 아래 명령으로 해당 설치본의 결과를 집계할 수 있다.

```powershell
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1 -PrepareManual -InstallerPath $installerPath
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1 -CheckRequiredManual -InstallerPath $installerPath
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1 -CheckAppleReopen -InstallerPath $installerPath
```

저장소 루트에서 현재 설치 파일에 맞는 수동 점검 자료를 준비할 수 있다.

```powershell
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1 -PrepareManual
```

`target/manual-verification/<설치 파일의 전체 SHA-256>/`에 `required-10-user.md`와 빈 `required-10-user.json`을 만든다. 점검표에는 필수 학습지 10개의 SHA-256 앞 12자리와 기대 시트 수가 들어 있다. Pages·Keynote 재열기 점검표와 결과 양식도 같은 폴더에 만든다. 같은 설치 파일로 다시 실행해도 작성한 기록은 보존된다. 이 명령은 샘플을 열거나 저장소의 점검 결과를 갱신하지 않는다.

1. **C10**. leafcanvas에서 원본을 열고 모든 시트의 배치를 확인한다. 학습지에 있는 글·표·컨트롤을 편집하고, 그림과 기존 펜 획을 확인한다. 적용 가능한 그림 편집도 확인한 뒤 **편집본 저장**으로 별도 사본을 만든다.
2. **C11**. 같은 사본을 Apple Numbers에서 열어 복구 경고 없이 열리는지, 방금 고친 값과 다른 요소가 유지되는지 확인한다. 수식의 입력 셀을 수정했다면 수식과 계산 결과를 각각 확인한다. 개인정보가 있는 파일은 기기에서 직접 연다.
3. 각 파일의 SHA-256 앞 12자리와 C10·C11 통과 여부를 기록한다. 실패한 경우 동작과 경고 문구, 앱 버전을 적는다. 본문·원본·저장본·화면은 공유하지 않는다.

### 해시로 열기와 결과 기록

현재 설치 후보의 로컬 도우미를 사용할 때는 점검표의 SHA-256 앞 12자리와 이미 승인된 원본 폴더를 지정한다. 도우미는 검증 기록의 후보 실행 파일 전체 해시를 대조한 뒤 문서를 Windows 편집기에서 연다. 터미널에는 학습지 해시와 실행 요청 상태만 표시한다. 앱을 열 때 자동 시험에 사용한 WebView2 디버깅과 런타임·프로필 재정의 환경 변수는 자식 프로세스에서 지운다. [WebView2 환경 변수](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/webview2-idl?view=webview2-1.0.1587.40)

```powershell
$kit = 'target/manual-verification/03AF325FF884B1DACAF13C1B8BD903083B36E1A2FE19953630DAA442CE35F609'
$sha = '점검표의 대문자 12자리'
$approvedFolder = '승인된 원본 폴더 경로'
pwsh -NoProfile -File "$kit/Check-Worksheets.ps1" open -WorksheetSha $sha -SamplesDirectory $approvedFolder
pwsh -NoProfile -File "$kit/Check-Worksheets.ps1" record -WorksheetSha $sha -C10 통과
pwsh -NoProfile -File "$kit/Check-Worksheets.ps1" status
```

C11을 직접 확인한 다음에는 같은 방식으로 `-C11 통과` 또는 `-C11 실패`를 지정한다. 기록 명령은 지정한 결과만 바꾸고 나머지 항목을 보존한다. Apple Numbers에서 편집본을 확인하는 단계는 점검자가 직접 수행한다.

다른 설치본은 `-PrepareManual -InstallerPath $installerPath`로 결과 양식을 만든 뒤 아래 명령을 사용한다. 공용 점검표에 합칠 때는 검토한 `required-10-user.json`을 `docs/verification/required-10-user.json`에 저장한다.

```powershell
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1 -RecordRequiredManual -InstallerPath $installerPath -WorksheetSha $sha -C10 통과
```

다른 후보의 해시 열기는 승인된 원본 폴더, 그 후보의 실행 파일과 검증 기록에 있는 실행 파일 전체 SHA-256을 명시해 실행할 수 있다.

```powershell
$env:LEAFCANVAS_SAMPLES = $approvedFolder
$env:LEAFCANVAS_DESKTOP_EXE = $verifiedExecutable
$env:LEAFCANVAS_DESKTOP_SHA256 = $verifiedPayloadSha
cargo run --locked --release -p xtask --target-dir target/worksheet-helper-build -- local-samples --open-required $sha
```

합성 자료로 같은 학습지의 C10·C11 분리 기록, 기존 결과 보존, 잘못된 해시 거부와 실패 출력의 경로 가림을 확인했다. 현재 후보의 실제 수동 결과 파일은 통합 검증 전후 해시가 일치했다.

수동 결과 양식의 예시는 아래와 같다.

```json
{
  "installer_sha256": "<설치 파일 SHA-256 64자리>",
  "results": [
    { "sha": "<점검표의 SHA-256 앞 12자리>", "C10": "통과" }
  ]
}
```

사용자가 확인한 항목만 `통과` 또는 `실패`로 기록한다. `pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1`을 실행하면 현재 설치 파일 해시와 일치하는 결과가 반영된다. 비워 둔 항목은 대기로 표시된다.

같은 점검표에서 C1–C8은 현재 배포 CLI의 해시와 기능 검사 기록을 대조한다. C9는 가림 PDF 실행기가 기록한 실행 파일 해시를 현재 NSIS의 실행 파일과 대조한다. 7-Zip은 저장소의 로컬 도구 또는 `PATH`에서 찾으며, 별도 경로는 `-ArchiveTool`로 전달할 수 있다. 해시가 일치하는 기록을 확인할 수 없으면 해당 자동 항목은 대기로 표시된다.

## Pages·Keynote 편집본 재열기

`apple-reopen-user.md`에는 Pages 본문, Keynote 도형 글, 그림 이동, 크기, 배치의 다섯 사례가 있다. 원래 앱에서 만든 개인정보 없는 원본으로 검증한다. leafcanvas에서 각 사례의 사본을 저장하고 원래 앱에서 직접 연 뒤, 새 사본으로 다시 저장하고 재열기한다. 해당 편집 시험 단추가 없어서 시작하지 못한 사례는 대기로 둔다.

점검표의 예시에 맞춰 `apple-reopen-user.json`에 확인 결과를 기록한다. 원본과 leafcanvas에서 저장한 사본의 해시 앞 12자리만 파일 식별자로 쓴다. 결과 확인은 아래 명령으로 한다.

```powershell
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1 -CheckAppleReopen
```

이 명령은 현재 설치 파일에 연결된 양식을 읽어 사례별 결과와 대기 수를 표시한다. 결과는 Pages·Keynote의 해당 사례에 적용한다. 필수 10개 학습지의 C10·C11과 별도로 기록한다.

## Pages·Keynote 비교 증거

원래 앱에서 개인정보 없는 문서를 직접 만든다. 원본을 보관하고, 같은 문서에서 글 또는 객체 위치 한 곳만 바꿔 별도 사본으로 저장한다. 입력 두 개의 확장자는 서로 같아야 한다.

Pages의 본문을 확인할 때는 원본과 함께 무변경 저장본, 한 글자만 교체한 저장본을 각각 만든다. 같은 인코딩 길이의 글자끼리 교체한다. 예를 들어 `가`를 `나`로 바꾸고 줄바꿈과 다른 문단은 그대로 둔다. 원본을 기준으로 두 사본을 각각 비교해 앱의 저장 과정에서 함께 바뀌는 필드를 확인한다.

```powershell
cargo run --release -p xtask -- local-samples --compare-other-kind before.pages after.pages
cargo run --release -p xtask -- local-samples --compare-other-kind before.key after.key
```

실행기는 SHA-256 앞 12자리, 비교 상태, 바뀐 숫자 필드 경로와 개수를 기록한다. 확인된 Pages 본문은 글자별 길이와 글 조각 경계, 필드 12·17의 바이트 보존 여부, 글 교체만으로 비교 대상 본문을 재현했는지도 보고한다. 저장 전후 객체를 안정적으로 대응할 수 없으면 비교를 거부한다. 실제 수정본 재열기 결과는 원래 앱에서 따로 확인한다.

## 개별 저장 연산 (L4)

날짜: 2026-11-24. Phase 8의 **L4 확인 ①은 사용자 확인 대기**다. 자동 L1–L3 통과는 실제 앱 호환성 판정을 대신하지 않는다.

1. 사용자가 직접 `cargo run -p xtask -- l4-kit --in <입력폴더> --out <출력폴더>`를 실행한다. 기본 출력 폴더 `l4-kit/`는 Git에서 제외한다. 원본을 보관하고 출력 폴더의 점검표와 연산별 저장본을 사용한다. 외부 AI는 합성 fixture로만 이 명령을 실행한다.
2. 사용자가 iCloud 웹·Mac·iPad의 원래 앱에서 편집본을 **직접** 연다. 웹 업로드·로그인·문서 열기를 자동화하지 않는다. 개인 자료의 외부 전송 여부도 사용자가 직접 결정한다.
3. 복구·손상 경고가 없는지 확인하고 모든 시트를 연다. 편집 대상 이외의 이미지, 글, 표, 기존 획, 잠금, 그룹, 쌓임 순서와 지원하지 않는 객체가 유지되는지 원본과 대조한다.
4. 이동: 음수 좌표·10,000pt 초과 좌표도 확인한다. 크기: 도형 경로와 이미지 마스크가 함께 바뀌는지 본다. 글: 한글·이모지·빈 글·여러 줄과 첫 구간 서식 합치기를 확인한다. 셀: 답 글만 바뀌는지 본다. 컨트롤: 체크박스·0–5 별점·팝업 선택이 정상인지 확인한다. 잠금 연산을 지원하면 잠금·해제도 확인한다.
5. 원래 앱에서 다시 저장하고 닫았다가 열어 같은 결과인지 확인한다. 입력 SHA 앞 12자리·연산·앱/버전·날짜·경고 여부·통과/실패를 출력 점검표에 기록한다. 개인정보가 있는 본문이나 화면을 저장소에 넣지 않는다.
6. 실패하면 해당 연산을 통과로 표시하지 않는다. 재현에 필요한 **사용자가 직접 만든 비개인 소형 차이쌍**으로 조사한다. `docs/format/write-safety.md`의 연산별 L4 상태는 확인 후에만 갱신한다.

`preview.jpg`와 `QuickLook/` 미리보기는 보존되므로 **편집 뒤에도 예전 모습이 보일 수 있다**. 파일 탐색기나 웹 목록의 축소 그림으로 판단하지 말고 문서 본문을 연다. 합성 fixture는 우리 리더의 검사용 최소 패키지이며 실제 앱에서 열림을 보장하지 않는다.

실제 앱 확인이 끝나기 전 제품 UI는 해당 저장 연산을 ‘시험 중’으로 표시해야 한다. 실패한 연산은 비활성화한다(후속 UI 단계).


Phase 9: **L4 check ② pending (user)**. 키트는 삭제·글상자·단색 PNG 이미지 추가본과 각 `.metadata.json`의 생성 방식/대상 ID를 포함한다. 삭제 대상만 사라졌는지, 새 글의 한글·이모지·줄바꿈과 배치, 새 그림의 화소·크기·배치가 맞는지 확인한다. 기존 이미지·공유 서식·글 저장소·잠금·미지원 객체는 원본과 비교한다. 새 펜 생성과 100획 성능은 이번 사용자 결정으로 보류다.

## 구형 저장본 확인 ③

L4 check ③ pending (user): does the current Apple app open the re-saved legacy file?

지휘자 또는 사용자가 `xtask l4-kit`으로 구형 편집본 묶음을 만든 뒤 현재 참조 앱에서
직접 열어 확인한다. Codex는 합성 자료에만 이 명령을 실행한다. 원본을 보관하고
이동·크기·글·셀·추가·삭제를 각 시트에서 확인한다. QuickLook은 이전 상태이므로
미리보기만으로 판단하지 않는다. 복구 경고·서식/배치 변화·빠진 객체와 앱 버전을
기록한다. 실패한 연산은 write-safety의 L4를 실패로 바꾸며 후속 UI에서 비활성화한다.
새 펜 생성은 v1.1 보류다.
