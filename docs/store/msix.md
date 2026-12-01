# Microsoft Store용 MSIX 패키지

작성: 2026-12-01. 조사한 문서는 모두 Microsoft Learn·Tauri 공식 문서이며, 확인하지 못한 것은 「확인 못 함」으로 적었다.
이 문서의 패키지는 **서명하지 않았고 설치·실행해 보지 않았다.** 묶기와 풀어서 대조하기까지만 확인했다.

## 1. 만드는 법

```powershell
# 로고를 바꿨을 때만 (apps/desktop/msix/Assets 를 다시 그림)
pwsh -NoProfile -File apps/desktop/msix/Generate-Assets.ps1

# 패키지 묶기 (앱은 다시 빌드하지 않고 -Payload 폴더를 그대로 넣는다)
pwsh -NoProfile -File scripts/Build-Msix.ps1 `
  -Payload target/functionality/release-oss-20261201/candidate/payload `
  -IdentityName "<Package/Identity/Name>" `
  -Publisher "<Package/Identity/Publisher>" `
  -PublisherDisplayName "<Package/Properties/PublisherDisplayName>" `
  -Version 1.0.0.0
```

- 결과: `target/store/<IdentityName>_<Version>_<아키텍처>.msix`. 같은 이름의 파일이 있으면 덮어쓰지 않고 실패한다.
- 스크립트가 하는 일: 새 작업 폴더(`target/msix-work-<시각>-<PID>`)에 앱 폴더·매니페스트·로고를 모음 → `makepri`로 `resources.pri` → `makeappx pack` → `makeappx unpack`으로 다시 풀어 매니페스트·Identity·앱 파일 전체 SHA-256·로고 수를 대조 → 작업 폴더 삭제(`-KeepWork`면 남김). 검증에 실패하면 만든 패키지도 지운다.
- Windows SDK 도구는 설치된 것 중 가장 새 버전을 찾는다. 아키텍처는 실행 파일 머리말에서 읽는다.
- 파일
  - `apps/desktop/msix/AppxManifest.template.xml` — 매니페스트 템플릿(`{{자리}}`를 스크립트가 채움)
  - `apps/desktop/msix/Generate-Assets.ps1`, `apps/desktop/msix/Assets/*.png` — 프로젝트 아이콘 그림을 그대로 크기별로 그린 로고 19개
  - `scripts/Build-Msix.ps1`

### Partner Center 값 → 매개변수

Partner Center에서 앱을 고른 뒤 **Product management → Product identity**에 나오는 값을 **글자 그대로**(대소문자·공백·구두점 포함) 붙여 넣는다.

| Partner Center 표시 | 매개변수 | 매니페스트 위치 |
|---|---|---|
| Package/Identity/Name | `-IdentityName` | `Identity@Name` |
| Package/Identity/Publisher (`CN=…`) | `-Publisher` | `Identity@Publisher` |
| Package/Properties/PublisherDisplayName | `-PublisherDisplayName` | `Properties/PublisherDisplayName` |
| 예약한 앱 이름 | `-DisplayName` (기본 `leafcanvas`) | `Properties/DisplayName`, `VisualElements@DisplayName` |
| (직접 정함) | `-Version` | `Identity@Version` |

- 버전은 네 부분이고 **네 번째는 0**(스토어가 씀), **첫 부분은 0이면 안 된다.** `tauri.conf.json`의 0.1.0에서 나오는 기본값 `0.1.0.0`은 묶이기는 하지만 스토어 규칙에 맞지 않으므로 제출용은 `-Version 1.0.0.0`처럼 준다(스크립트가 경고한다). 다음 제출은 더 큰 번호여야 기존 사용자에게 업데이트된다.
- Package Family Name, Store ID는 매니페스트에 넣지 않는다.

## 2. 조사 결과

### 2-1. Win32 앱을 스토어에 올리는 두 방법

| | (가) MSIX 패키지 업로드 | (나) EXE/MSI 설치 파일 URL 제출 |
|---|---|---|
| 서명 | 개발자 서명 불필요. 스토어가 인증 통과 뒤 Microsoft 인증서로 다시 서명하고 기존 서명은 교체 | 스토어가 서명하지 않음. 설치 파일과 그 안의 모든 PE 파일을 Microsoft Trusted Root Program에 속한 CA 인증서로 개발자가 서명해야 함 |
| 호스팅 | Microsoft CDN | 개발자가 버전이 든 HTTPS 직접 링크를 운영, 제출 뒤 파일이 바뀌면 안 됨 |
| 조용한 설치 | 해당 없음(스토어가 설치) | 필수(UAC 창만 허용). Tauri NSIS는 `/S` |
| 업데이트 | 스토어가 처리(높은 버전 패키지를 새로 제출) | 새 버전마다 새 URL을 Partner Center에 제출. Tauri 문서는 설치본이 자동 업데이트를 처리해야 한다고 적음 |
| 그 밖 | `runFullTrust` 사용 이유를 제출 때 적어야 함 | 내려받기형(웹) 설치 파일 금지, PC 전용, 비게임만(정책 10.2.9), 설치 성공률이 낮으면 안 됨(10.4.4) |

- 지금 설치본은 서명이 없으므로 (나)는 인증서를 사야 한다. (가)는 인증서가 필요 없다 → 이 문서는 (가)를 준비한다.
- Tauri 공식 문서는 (나)만 다룬다("Currently Tauri only generates EXE and MSI installers"). MSIX는 Tauri가 만들어 주지 않으므로 이 저장소의 스크립트로 직접 묶는다.
- 출처: [MSIX 패키지 요구 사항](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements), [MSI/EXE 요구 사항](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msi/app-package-requirements), [스토어 정책 7.20](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies), [Tauri: Microsoft Store](https://v2.tauri.app/distribute/microsoft-store/)

### 2-2. 전체 신뢰 데스크톱 앱의 매니페스트

- `Identity`: `Name`, `Publisher`, 네 부분 `Version`, `ProcessorArchitecture`
- `Properties`: `DisplayName`(스토어에 예약한 이름), `PublisherDisplayName`, `Logo` 필수. `Description`은 선택
- `Resources/Resource Language` — `ko-KR` 하나만 넣었다. 영어를 추가하려면 문자열 리소스(resw)가 필요해서 넣지 않았다
- `Dependencies/TargetDeviceFamily Name="Windows.Desktop"` — `MinVersion="10.0.17763.0"`(Windows 10 1809), `MaxVersionTested="10.0.26100.0"`. 이 두 숫자는 우리가 고른 값이다(문서 예시는 더 옛 숫자)
- `Capabilities`: `rescap:Capability Name="runFullTrust"`(제한된 기능)
- `Application`: `Executable` + `EntryPoint="Windows.FullTrustApplication"`. 문서에 따르면 이것은 `uap10:RuntimeBehavior="packagedClassicApp"` + `uap10:TrustLevel="mediumIL"`과 같고, uap10은 Windows 10 2004(19041)부터라서 MinVersion이 그보다 낮은 지금은 EntryPoint를 쓴다
- `uap:VisualElements` 필수 속성: `DisplayName`, `Description`, `BackgroundColor`, `Square150x150Logo`, `Square44x44Logo`. `DefaultTile`·`SplashScreen` 등 자식 요소는 모두 선택
- 로고: 필수는 `Square150x150Logo`(150×150), `Square44x44Logo`(44×44), `Properties/Logo`(스토어 로고, 50×50으로 만듦). 배율별(scale-100/200/400)·`targetsize-*`·`altform-unplated` 파일은 선택이며, 넣으면 `resources.pri`가 필요하다(스크립트가 만든다). 넓은 타일·큰 타일·시작 화면 그림은 넣지 않았다
- 파일 연결: `uap:Extension Category="windows.fileTypeAssociation"` 안에 `uap3:FileTypeAssociation Name="소문자·공백 없음"`과 `uap:SupportedFileTypes/uap:FileType`. `.numbers`·`.pages`·`.key`를 연결 하나씩으로 넣었고, 앱이 경로 하나만 받으므로 `MultiSelectModel="Single"`로 했다
- 출처: [수동 패키징](https://learn.microsoft.com/en-us/windows/msix/desktop/desktop-to-uwp-manual-conversion), [uap:VisualElements](https://learn.microsoft.com/en-us/uwp/schemas/appxpackage/uapmanifestschema/element-uap-visualelements), [Application 요소](https://learn.microsoft.com/en-us/uwp/schemas/appxpackage/uapmanifestschema/element-application), [패키징 확장(파일 연결)](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/desktop-to-uwp-extensions), [uap3:FileTypeAssociation](https://learn.microsoft.com/en-us/uwp/schemas/appxpackage/uapmanifestschema/element-uap3-filetypeassociation), [기능 선언](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/app-capability-declarations)

### 2-3. WebView2 런타임

- Windows 11: "The Evergreen Runtime is preinstalled onto all Windows 11 devices"
- Windows 10: 보장하지 않는다. "Microsoft installed the WebView2 Runtime to all eligible Windows 10 devices", "A small number of Windows 10 devices don't have the WebView2 Runtime installed". Microsoft는 없는 경우를 처리하라고 권한다(함께 배포하거나 내려받기 페이지로 안내)
- MSIX에서 런타임을 함께 설치하게 하는 `win32dependencies:ExternalDependency`는 문서상 **App Installer로 설치할 때만** 적용되고 다른 방식으로 설치되면 무시된다. 스토어 설치에 적용되는지는 확인 못 함(적용 안 되는 것으로 읽힌다)
- Tauri 문서는 EXE/MSI 제출 때 오프라인 설치 방식을 쓰라고만 하고 MSIX는 다루지 않는다
- leafcanvas는 시작할 때 런타임이 없으면 한국어 안내 창을 띄우고 끝낸다(`main.rs`). 정책 10.4.1("호환되지 않으면 시작할 때 알려야 함")에는 맞지만, 정책 10.2.4에 따라 **스토어 설명 첫머리에 WebView2 런타임이 필요하다고 적는 것이 안전하다.** 고정 버전 런타임을 패키지에 넣는 방법도 있으나 250MB 이상 커진다
- 출처: [WebView2 배포](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution), [Evergreen과 고정 버전](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/evergreen-vs-fixed-version), [ExternalDependency](https://learn.microsoft.com/en-us/uwp/schemas/appxpackage/uapmanifestschema/element-win32dependencies-externaldependency), [Tauri: Windows Installer](https://v2.tauri.app/distribute/windows-installer/)

### 2-4. Partner Center 절차

1. **계정 등록**: https://storedeveloper.microsoft.com 에서 시작해야 새 절차가 적용된다. 개인·회사 모두 **등록비 없음**(다른 경로로 들어가면 옛 절차가 나온다고 적혀 있음). 개인 계정은 개인 Microsoft 계정으로 로그인하고 **정부 발급 신분증과 셀카**로 본인 확인을 한다. 한국에서의 세부 사항(받는 신분증 종류 등)은 확인 못 함. 개인 → 회사 전환은 안 된다. 정책 10.14: 업무·직업과 관련해 배포하면 회사 계정이어야 한다
2. **이름 예약**: 이름은 스토어 전체에서 유일해야 한다. 예약 뒤 3개월 안에 쓰지 않으면 예약이 풀린다. 상표인 이름은 삭제될 수 있다
3. **Identity 값 확인**: Product management → Product identity (위 표)
4. **패키지 업로드**: `.msix`, `.msixupload`, `.msixbundle`(및 appx 계열)을 받는다. `.msix` 하나만 올려도 된다. Identity가 다르면 어떤 오류가 나는지는 확인 못 함(문서는 "값이 정확히 같아야 한다"고만 함)
5. **속성**: 범주 필수. 개인정보 질문에 「예」면 개인정보 처리방침 URL 필수. 정책 10.5.1은 "Desktop Bridge and Win32 products"는 **항상** 개인정보 처리방침이 있어야 한다고 한다 → `runFullTrust` 앱이므로 URL을 준비해야 한다. 웹사이트는 선택, 지원 연락처는 Xbox에만 필수
6. **연령 등급**: 첫 제출 때 IARC 설문에 답한다(게시자 이름·이메일이 IARC에 전달됨)
7. **제출 옵션**: 제한된 기능마다 "왜 필요하고 어떻게 쓰는지"를 적는다. Notes for certification은 사람이 읽는다
8. **인증**: 최대 영업일 3일. 통과 뒤 보통 15분 안에 목록에 보인다. 보안 검사 → 기술 검사(Windows App Certification Kit) → 내용 검사 순
- 출처: [계정 열기](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/open-a-developer-account), [이름 예약](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/reserve-your-apps-name), [Identity 보기](https://learn.microsoft.com/en-us/windows/apps/publish/view-app-identity-details), [패키지 업로드](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/upload-app-packages), [앱 속성](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/enter-app-properties), [연령 등급](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/age-ratings), [제출 옵션](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/manage-submission-options), [인증 과정](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-certification-process)

`runFullTrust` 설명 초안(영어로 내는 것이 무난하다):

> leafcanvas is a classic Win32 desktop application (Rust + WebView2) packaged as MSIX. It needs runFullTrust to run as a full-trust desktop process: it opens and saves document files at paths the user chooses with the standard file dialogs, by drag and drop, or by file association. It does not use the network, install drivers or services, or run in the background.

### 2-5. 다른 회사 파일 형식을 여는 앱과 정책

- **10.1.1**: "Your product must not in any way attempt to mislead customers as to its actual features, functionality, or relationship to other products.", "Your product title or name must be unique and must not contain marketing or descriptive text, including extraneous use of keywords.", "Your product must not use a name, images, or any other metadata that is the same as that of other products unless the product is also published by you.", "Your product must not claim to be from a company … if you do not have permission to make that representation."
- **10.1.3**: 검색어는 7개 이하이고 "Not use other product titles unless those products are also published by you."
- **11.2**: "All content in your product and associated metadata must be either originally created by the application provider, appropriately licensed from the third-party rights holder, used as permitted by the rights holder, or used as otherwise permitted by law."
- 이름 예약 문서: "Using a trademarked name could lead to your app being removed from the Store"
- 정리: 앱 이름·아이콘·검색어에는 다른 회사 제품 이름을 넣지 않는다. 설명에서 「`.numbers` 확장자 파일을 연다」처럼 호환 사실만 적고, 제휴·공식 제품으로 보일 표현과 상대 로고·화면은 쓰지 않는다. 설명에 제품 이름을 사실 서술로 쓰는 것이 허용되는지는 정책 문구만으로는 확정할 수 없다(심사 판단). 매니페스트의 파일 종류 이름도 중립적인 말로 썼다

## 3. 패키지 안에서 달라질 수 있는 동작 (코드 읽기 결과, 실행 확인 아님)

`apps/desktop/src-tauri/src/*.rs`와 `tauri.conf.json`을 읽은 결과다.

- **실행 파일 옆에 쓰기**: 없음. `current_exe`를 쓰지 않고, 저장은 사용자가 고른 경로 옆 임시 파일 → 이름 바꾸기다. 패키지 폴더(`C:\Program Files\WindowsApps\…`)는 읽기 전용이지만 영향 없다
- **레지스트리**: 앱 코드에 쓰기 없음. WebView2 런타임 확인(`tauri::webview_version`)은 읽기만 한다
- **WebView2 사용자 데이터 폴더**: 기본은 `%LOCALAPPDATA%\dev.leafcanvas.desktop\EBWebView`. 패키지 앱은 Windows 10 1903 이상에서 AppData 아래 새 파일이 패키지 전용 위치로 돌려지므로 동작은 하고, 제거하면 함께 지워진다. 1903보다 낮은 판(1809)은 쓰기 시 복사 방식이라 문서상 동작이 다르다. 환경 변수 `WEBVIEW2_USER_DATA_FOLDER`는 그대로 쓸 수 있다
- **파일 연결로 열기**: 앱은 인자가 정확히 하나면 그 경로를 연다(`pdf::arguments`의 `[파일]`). 패키지된 전체 신뢰 앱이 연결로 실행될 때 경로가 명령줄 인자로 온다는 것을 Microsoft 문서에서 **명시적으로 확인하지 못했다**(확장 문서의 `Parameters="… "%1""` 예와 `UseUrl`의 "on the command line" 문구가 간접 근거). 인자가 둘 이상이면 앱은 사용법 오류로 끝나므로 `MultiSelectModel="Single"`을 넣었다. **설치해서 더블클릭으로 확인해야 한다**
- **단일 인스턴스**: 처리 없음. 파일마다 새 프로세스가 뜬다(NSIS판과 같다)
- **외부 링크**: `explorer.exe <주소>`를 실행한다. 패키지 안에서도 될 것으로 보이나 확인 안 함
- **끌어다 놓기·파일 대화 상자·PDF 저장**: 전체 신뢰라 경로 접근은 같다. 다만 사용자가 `%LOCALAPPDATA%`·`%APPDATA%` 아래를 저장 위치로 고르면 패키지 전용 위치로 돌려져 탐색기에서 안 보일 수 있다
- **`--export-pdf` 명령줄**: 패키지 앱은 시작 메뉴 항목으로 실행되므로 명령줄로 부를 길이 없다(실행 별칭을 선언하지 않았다). 시험 스크립트용 기능이라 스토어판에서는 쓰지 않는 것으로 본다
- **NSIS 전용 설정**: `bundle.targets: ["nsis"]`, `bundle.windows.nsis`, `webviewInstallMode: skip`, `createUpdaterArtifacts: false`. MSIX에는 쓰이지 않는다. 업데이터가 없으므로 "스토어로만 업데이트"와 충돌하지 않는다. NSIS판은 파일 연결을 등록하지 않으므로 파일 연결은 MSIX판에서 처음 생긴다
- 같은 PC에 NSIS판과 스토어판을 함께 깔 수 있다(식별자가 달라 서로 덮어쓰지 않음). WebView2 프로필은 따로 쓴다

## 4. 남은 위험

1. **설치·실행을 한 번도 안 했다.** 이 패키지는 서명이 없어 그대로 설치되지 않는다. 실제 동작(시작, 파일 연결, 저장, WebView2 프로필)은 스토어 비공개 배포(패키지 플라이트 또는 숨김 목록)나 개발자 모드의 `Add-AppxPackage -Register`로 사람이 확인해야 한다
2. **Windows App Certification Kit을 돌리지 않았다.** 제출 전에 권장되는 검사다
3. **버전 0.x는 스토어가 받지 않는다.** 제출용 버전 체계를 정해야 한다(예: 1.0.0.0부터)
4. **WebView2가 없는 Windows 10**에서는 안내 창만 뜨고 실행되지 않는다. 설명에 요구 사항을 적지 않으면 10.2.4·10.4 위반으로 볼 여지가 있다
5. **파일 연결 인자 전달**을 문서로 확정하지 못했다(3절)
6. **`.key` 확장자**는 다른 용도의 파일에도 흔히 쓰인다. 연결을 선언하면 「연결 프로그램」 목록에 leafcanvas가 나오고, 열면 오류 안내가 뜰 수 있다. 빼는 것도 방법이다
7. **상표**: 설명 문구는 심사 판단에 달려 있다(2-5)
8. **개인정보 처리방침 URL**이 아직 없다. 전체 신뢰 앱은 필수다(네트워크를 쓰지 않는다는 내용이라도 있어야 함)
9. **계정 종류**: 교사 개인의 비상업 배포면 개인 계정이 맞지만, 판단은 사용자 몫이다(10.14)
10. `MinVersion 10.0.17763.0`·`MaxVersionTested 10.0.26100.0`은 고른 값이다. 1809~1903 미만에서의 AppData 동작은 시험하지 않았다. 문제가 되면 MinVersion을 올린다
11. x64 패키지 하나뿐이다. ARM64 기기는 에뮬레이션으로 실행한다
12. 로고는 프로젝트 아이콘을 그대로 키운 것이다. 스토어 목록용 화면 캡처·홍보 그림은 따로 필요하다

## 5. 사용자가 Partner Center에서 직접 할 일

1. https://storedeveloper.microsoft.com 에서 개인 개발자 계정 만들기(신분증·셀카 본인 확인)
2. 앱 이름 `leafcanvas` 예약(이미 쓰이면 다른 이름 → `-DisplayName`도 같이 바꿈)
3. Product identity의 세 값을 복사해 `Build-Msix.ps1`을 `-Version 1.0.0.0`으로 다시 실행
4. 개인정보 처리방침 페이지를 만들어 URL 준비
5. 제출 만들기: 가격(무료)·판매 지역, 속성(범주, 개인정보 URL), 연령 등급 설문, 패키지 업로드, 스토어 목록(한국어 설명·화면 캡처 — 설명 첫머리에 WebView2 런타임 필요 명시), 제출 옵션의 `runFullTrust` 설명, 인증 메모
6. 공개 전에 숨김 또는 플라이트로 먼저 받아 설치·파일 연결·저장을 확인
7. 제출 후 인증 결과(최대 영업일 3일) 확인
