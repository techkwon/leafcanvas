# Windows 데스크톱

leafcanvas를 시작하려면 현재 Windows 계정에서 Microsoft Edge WebView2 Runtime을 사용할 수 있어야 합니다. 시작 오류에 WebView2 Runtime이 표시되면 런타임을 준비한 뒤 leafcanvas를 다시 실행합니다.

설치 후 **파일 열기**로 학습지를 선택합니다. **편집본 저장**은 네이티브 저장 창을, **PDF로 저장**은 PDF 출력 창을 엽니다. 저장 전 변경이 있는 상태에서 새 문서를 열거나 창을 닫으면 계속 편집하거나 변경을 버릴 수 있습니다.

최신 설치 파일의 저장·재열기·창 닫기와 화면 확인 결과는 [UI와 기능 검증 기록](../../docs/verification/2026-11-26-ui-ux.md)에 있습니다.

배포 파일을 점검하려면 NSIS에서 `leafcanvas.exe`를 `target/package-qa/`에 추출한 뒤 저장소 루트에서 아래 순서로 실행합니다. 두 스크립트는 합성 학습지로 검증하며, 두 번째 스크립트는 첫 번째 스크립트가 저장한 편집본을 다시 엽니다.

```powershell
pwsh -NoProfile -File scripts/Test-DesktopGui.ps1 -UseOpenDialog -Executable target/package-qa/leafcanvas.exe
pwsh -NoProfile -File scripts/Test-DesktopLifecycle.ps1 -ReopenSavedFixture -Executable target/package-qa/leafcanvas.exe
```

Windows 호스트에서 `scripts/Test-DesktopPrerequisite.ps1 -Executable target/package-qa/leafcanvas.exe`를 실행하면 시험 프로세스에서만 WebView2가 없는 상태를 재현합니다. 시작 안내 뒤의 종료, 자동 PDF의 실패 코드와 기존 출력 보존을 확인합니다.

Windows 버전 간 업그레이드는 `scripts/Test-DesktopUpgrade.ps1`에 두 x64 NSIS 경로와 `-PreviousVersion`, `-NextVersion`을 전달해 검증합니다. 같은 버전의 서로 다른 빌드를 비교할 때는 `-SameVersion`을 지정합니다. `-Interactive`는 일반 설치 화면을 사용하며, 버전 간 업그레이드에서는 ‘제거하지 않기’, 동일 버전에서는 ‘컴포넌트 추가 및 재설치’를 확인합니다. 기존 설치나 실행을 감지하면 시험을 중단합니다. 새 시험 폴더에서 설치 경로의 재사용, 이전 합성 저장본의 재열기와 시험 제거를 확인합니다.

## 구현과 빌드 이력

공용 UI를 Tauri 2 + WebView2에 넣는다. 네이티브 코어는
`lc-wasm::native::NativeService`이며 웹에서는 이 모듈이 컴파일되지 않는다.
모든 Cargo 명령에 `CARGO_BUILD_JOBS=4`를 적용한다. 라이선스는 MIT 또는 Apache-2.0이다.

2026-11-25 최신: 사용자가 여섯 라이선스 예외 승인을 철회했다. `vendor/option-ext`의
자체 contains 구현과 수정 `vendor/tauri-utils`의 html5ever/자체 DOM 연결부로 교체했다.
Windows x64 그래프의 원본 MPL 구성 요소·dom_query와 target-lexicon은 없고 예외0개로
셸 deny가 통과했다. 이름/버전 호환 때문에 자체 option-ext는 로컬 경로로 트리에 남는다.
원본과 수정분의 구분은 `vendor/README.md`, 최종 검증은 `docs/plan/progress.md`를 따른다.

NSIS 빌드·크기·실물 내용·고지 해시 검사는 재시도에서도 통과했다(2,510,597바이트).
이전 설정 전달 방식의 GUI 실행은 Tauri setup의 접근 거부(os error 5)로 종료했다.
공개 builder API로 고친 뒤에도 가림 실행기는 첫 시트 계측을 완료하지 못했다.
Computer Use 실행과 추가 합성 시작 진단도 실행 정책에 거부됐다.
(2026-11-25 지휘자 호스트 검증) 합성 GUI 저장본 verify·실행 인자 표시는 `scripts/Test-DesktopGui.ps1`로 L1–L3 통과, 92MB 첫 시트 144.10ms·작업 집합 50,114,560바이트로 통과. 상세는 progress.md 마지막 절.
기준을 낮추거나 코어 시험을 GUI 수용 결과로 대체하지 않는다. Phase17 미착수.

```powershell
# 저장소 루트
$env:CARGO_BUILD_JOBS=4
$env:RUSTUP_TOOLCHAIN='stable'
$env:PATH="$PWD/target/tools/bin;$env:PATH"
$env:CARGO_HOME="$PWD/target/desktop-cargo-home"
$env:CARGO_NET_OFFLINE='true'
cargo deny --manifest-path apps/desktop/src-tauri/Cargo.toml --config apps/desktop/src-tauri/deny.toml check licenses
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
Push-Location apps/desktop
cargo tauri build
Pop-Location
pwsh -NoProfile -File scripts/Check-Desktop.ps1 -Installer <생성된NSIS경로> -ArchiveTool <7z실행파일>
```

데스크톱 셸은 `src-tauri/Cargo.toml`의 별도 워크스페이스다. Windows SDK가 필요
없는 코어·CLI·웹 워크스페이스와 구분하며, 루트 `cargo deny/test`는 셸 검증을
대신하지 않는다. 셸의 lock 파일과 캐시는 확보되어 있다.
Tauri의 개발/빌드 전처리도 Windows x64 셸 의존성의 허용 라이선스 검사를 강제한다.
허용되지 않은 라이선스가 나오면 진행을 멈춘다. 사용자 승인 없이 허용 목록을 넓히지 않는다.
`Desktop-Frontend.ps1`은 기존 npm shim 대신 설치된 Node의 npm CLI를 호출한다.
`cargo tauri dev`도 `apps/desktop`에서 실행한다. `before*Command`의 작업 위치는
그 폴더이며 자원 경로는 `src-tauri/tauri.conf.json`을 기준으로 한다.

네이티브 코어 계약 검증:

```powershell
cargo test -p lc-wasm --test native
node "C:/Program Files/nodejs/node_modules/npm/bin/npm-cli.js" --prefix apps/ui run test
pwsh -NoProfile -File scripts/Check-Desktop.ps1
```

실제 Windows 수용 검증은 자체 합성 `fixtures/synthetic/text.numbers`와
`legacy-model.numbers`만 사용한다. 만들어진 `leafcanvas.exe`에 합성 파일의
절대 경로를 실행 인자로 넘기고 첫 시트/파일 이름 표시를 확인한다. 같은 파일을
열기 대화 상자와 창에 끌어다 놓기로도 연다. 글·위치 변경 후 저장 대화 상자에서
`target/phase16-desktop/` 안에 편집본을 저장하고 UI의 연산 내보내기로 ops.json을
받아 다음 명령을 실행한다. UI·대화 상자·다운로드 검증은 현재 남아 있다.

```powershell
target/release/leafcanvas verify fixtures/synthetic/text.numbers target/phase16-desktop/편집본.numbers --expect target/phase16-desktop/ops.json --json
```

92MB 실제 자료의 성능은 가림 실행기 `local-samples --desktop`로만 측정한다.
이번 환경에서는 결과를 얻지 못했다. 로컬 지휘자는 5회 중앙값의 `lc-open-first-sheet`
구간과 Rust 프로세스 작업 집합을 측정해 1.0초/96MB를 판정해야 한다.
WebView2 프로세스 메모리는 구분해 기록한다. 현재 수치는 없다.

`lcmedia://`는 현재 문서 식별자/편집 판/참조 항목 번호만 받는다. 파일 경로는
받지 않는다. 저장 매체는 원본의 범위나 편집 저장 계획에서 읽고, 영상은 응답당
8MiB 이하로 읽는다. TIFF는 기존 코덱의 메모리 캐시(64MiB 상한)에서 PNG로
변환한다. HEIF/진짜 JP2는 자리 표시, 해독 없음. PDF는 동일한 로컬 주소를
pdf.js로 표시한다. 미디어/문서 전체를 base64 IPC로 보내거나 디스크 캐시하지 않는다.
문서를 바꾸면 이전 식별자의 요청, 편집하면 이전 판의 미디어 요청을 거부한다.

업데이트·통계·서명·추가 실행 파일·WebView2 설치·내려받기·기본 파일 연결은 없다.
외부 주소는 명시적 사용자 확인 후 운영체제의 기본 브라우저로 넘긴다. 앱 자체의
외부 연결은 CSP로 차단한다. 아이콘은 독자 작성 도형이며 SVG 원본과
`scripts/Generate-DesktopIcon.ps1`이 PNG/ICO 재생성 방법이다. 설치 파일 검사기는
정적 구성 검사와 실제 NSIS 크기·내용 검사를 구분한다. 실제 내용에 새로운 보조
항목이 있으면 검토가 필요하며 목록을 읽지 않고 통과시켜서는 안 된다.


API 확인 자료: [명령](https://v2.tauri.app/develop/calling-rust/),
[비동기 전용 프로토콜](https://docs.rs/tauri/latest/tauri/struct.Builder.html#method.register_asynchronous_uri_scheme_protocol),
[대화 상자](https://v2.tauri.app/plugin/dialog/),
[설정](https://v2.tauri.app/reference/config/),
[공개 전역 bridge](https://v2.tauri.app/reference/javascript/api/namespacecore/).

로컬 수용 재실행(잠금 그래프와 GUI를 각각 검증):

```powershell
cargo test --manifest-path apps/desktop/vendor/option-ext/Cargo.toml --target-dir target/option-ext-test
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml --test html
cargo tree --manifest-path apps/desktop/src-tauri/Cargo.toml --target x86_64-pc-windows-msvc -i target-lexicon
pwsh -NoProfile -File scripts/Generate-DesktopNotices.ps1 -Check
pwsh -NoProfile -File scripts/Test-Desktop.ps1
# 실제 합성 UI 편집본과 기록을 저장한 뒤에만 실행
pwsh -NoProfile -File scripts/Test-Desktop.ps1 -VerifyOnly
# 루트 workspace는 기본 Cargo 캐시를 사용
Remove-Item Env:CARGO_HOME
$env:LEAFCANVAS_SAMPLES="$PWD/samples"
$env:LEAFCANVAS_DESKTOP_EXE="$PWD/apps/desktop/src-tauri/target/release/leafcanvas.exe"
cargo run --release -p xtask -- local-samples --desktop
```

Tauri는 WebView2를 만들기 전에 데이터 폴더를 생성한다. 현재 tauri-runtime 2.11.2는
`WindowConfig.data_directory`를 실제 WebView 속성으로 옮기지 않는다. 따라서 셸은
호스트가 `WEBVIEW2_USER_DATA_FOLDER`를 지정했을 때만 자동 창 생성을 보류하고
`setup`에서 `WebviewWindowBuilder.data_directory(...)`로 경로를 직접 전달한다.
검증 프로필을 지정하지 않은 일반 실행은 기존 자동 창 생성을 사용한다.
이전 config_mut 방식의 실행은 setup 중 os error 5로 종료했다. 수정 뒤 실제 실행
결과는 progress.md의 최신 절을 따르며, 설정 전달 수정만으로 GUI 통과를 주장하지 않는다.
호스트의 정상 데스크톱 세션에서 위 스크립트를 실행하고 실제 저장본을 검증해야 한다.
측정 실행기는 실패 시 본문/예외 대신 완료 횟수와 확인 가능한 앱 종료 코드만 반환한다.
이 진단 정보가 출력돼도 첫 시트/메모리 수용 조건은 계속 실패한다.
고지에는 Windows Rust 도달 그래프(빌드 의존성 포함)와 UI의 preact/lucide-preact/pdfjs-dist
원문 라이선스가 들어 있다. Node 전용 선택적 canvas는 웹 빌드에 포함되지 않는다.

로컬 표준 검사에서 구형 XML info가 800ms 예산을 넘으면 CLI release도 다시 빌드한다.
토큰화는 전체 XML의 UTF-8/문자 유효성을 먼저 검사한 뒤 엔터티가 있는 값만 추가로
해독·검사한다. 원문 범위·알 수 없는 바이트·문법 검사와 기존 예산은 유지한다.


## Phase17 PDF 내보내기 · 호스트 검증

파일을 연 뒤 **인쇄 크기 → A4에 맞춤 / 원래 크기 → PDF로 저장**을 누른다.
네이티브 ‘PDF로 저장’ 대화 상자에서 `.pdf` 파일을 고른다. 한 시트는 한 쪽이다.
원래 크기는 각 시트의 내용 경계(음수 원점 포함)를 사용하며 빈 시트는 1pt 크기다.
A4는 세로 210×297mm 안에 비율을 유지해 중앙에 맞춘다. 여백·머리말·꼬리말은 없다.
인쇄 화면에는 편집 도구와 확대·이동 상태가 들어가지 않는다. 미지원 요소는 자리 표시다.
PDF 이미지는 화면용 캐시를 재사용하지 않고 최종 크기의 300dpi로 다시 그린다.
기존 4096px/16M픽셀 메모리 제한에 닿으면 해상도는 낮아진다. TIFF 등은 원본 해상도의
변환 이미지를 다시 읽고 디코딩 완료를 기다린다. 포함하지 않은 글꼴은 기존 대체 표를 따른다.

자동 실행은 앱 창·작업 표시줄을 표시하지 않고 같은 WebView2 엔진을 초기화한다.
이는 Rust CLI의 PDF 내보내기가 아니다. `target/release/leafcanvas.exe`(CLI)와
`apps/desktop/src-tauri/target/release/leafcanvas.exe`(앱)를 구분한다.

```powershell
$env:CARGO_BUILD_JOBS=4
# 합성 8개: 두 방식으로 생성, %PDF 및 쪽 수 검사, 임시 PDF·프로필 삭제
pwsh -NoProfile -File scripts/Test-Pdf.ps1
# 16건 결과와 기존 출력 보호 결과: target/phase17-pdf-host.json
# 필수 10개는 이 가림 실행기로만 검사. PDF 본문·그림을 출력하지 않는다.
$env:LEAFCANVAS_SAMPLES="$PWD/samples"
$env:LEAFCANVAS_DESKTOP_EXE="$PWD/apps/desktop/src-tauri/target/release/leafcanvas.exe"
cargo run --release -p xtask -- local-samples --pdf
# 합성 파일 단독 자동 실행(기본 A4, 선택 --original-size)
apps/desktop/src-tauri/target/release/leafcanvas.exe --export-pdf fixtures/synthetic/text.numbers target/합성.pdf
```

검증기는 Chromium이 생성한 압축되지 않은 쪽 사전/쪽 트리만 검사한다.
본문 문자열·주석·이미지 스트림 속 `/Type /Page`는 세지 않고, 해석 못 하는
압축 객체·간접 스트림 길이·손상 PDF는 실패한다. 일반 PDF 읽기 도구가 아니다.
`node --test scripts/pdf-check.test.mjs`는 이 오탐 방지를 검사한다.

창 생성이 금지된 Codex 샌드박스에서는 위 두 생성 검사를 실행하지 않는다.
호스트에서 실행해야 하며 합성 PDF 생성 통과는 현재 미검증이다. 필수10개 C9는
Phase17에서만 허용된 §6-5 수동 대체 상태다. 자동 실행도 불가능하면 사용자가
학습지를 열어 두 방식으로 저장하고 쪽 수=시트 수를 확인한다. 내용·화면을 외부로
보내지 않는다. 대화 상자 저장 취소·기존 PDF 교체·저장 후 재인쇄도 호스트에서 확인한다.

네이티브 경계는 WebView2의 `CallDevToolsProtocolMethod("Page.printToPDF")`다.
원격 디버깅 포트나 외부 연결은 만들지 않는다. `preferCSSPageSize`로 시트별
`@page` 크기를 사용한다. 결과의 base64는 Rust 안에서만 풀고, 같은 폴더의
새 임시 파일에 기록·sync 후 바꿔 끼운다. 인쇄 실패/취소는 기존 파일을 건드리지 않는다.
앱 자동 실행은 120초, 인쇄 콜백은 90초 제한이며 실패 시 종료 코드는 1이다.
호스트 실행기는 프로세스 트리와 임시 WebView2 프로필을 정리한다.
COM 호출에 필요한 unsafe는 `pdf.rs::export` 함수에만 국한했다(기본 deny 유지).
캐시에 있던 MIT/Apache 계열 webview2-com/windows/base64를 직접 명시했으며
라이선스 허용 목록·예외는 바꾸지 않았다.

재시도의 표준 검사는 모두 통과했다. 구형 경로 명령의 임시 좌표 벡터를 고정 배열로
바꾼 뒤 info 중앙값532.21ms로 기존800ms 기준을 통과했다. 실제 PDF 생성은 계속
호스트 확인 대기다. `Test-Pdf.ps1`은 합성16건을 전부 실행하며 기존 출력 교체와
손상 입력의 출력 보호를 검사한다. 인쇄 마스크 ID는 시트별로 분리하고 PDF 해상도는
상위 그룹의 배율·회전을 반영한다. 샘플은 위 가림 xtask 경로로만 검사한다.

API 근거: [WebView2 내부 프로토콜 호출](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2#calldevtoolsprotocolmethod),
[Chromium PDF 인쇄 매개변수](https://chromedevtools.github.io/devtools-protocol/tot/Page/#method-printToPDF).

## Phase18 측정과 최종 확인

```powershell
$env:CARGO_BUILD_JOBS=4
$env:LEAFCANVAS_SAMPLES="$PWD/samples"
$env:LEAFCANVAS_DESKTOP_EXE="$PWD/apps/desktop/src-tauri/target/release/leafcanvas.exe"
# 창을 실행하지 않는 모든 성능 행 + GUI 미검증 표시. 미검증이 남으면 종료1.
cargo run --release -p xtask -- perf
# 호스트 데스크톱에서만: 위 측정 + 웹·빈 창·앱 첫 시트·PDF 시간
cargo run --release -p xtask -- perf --host
# 별도의 PDF 수용 검사와 합성 GUI 편집·저장 검사
pwsh -NoProfile -File scripts/Test-Pdf.ps1
cargo run --release -p xtask -- local-samples --pdf
pwsh -NoProfile -File scripts/Update-RequiredChecklist.ps1
pwsh -NoProfile -File scripts/Test-DesktopGui.ps1
```

`perf --host`는 로컬 Vite preview와 Edge headless의 루프백 CDP를 테스트 중에만
사용하고 끝나면 프로세스·OS 임시 프로필·PDF를 지운다. Edge 경로가 다르면
`LEAFCANVAS_BROWSER_EXE`를 지정한다. 앱의 평상시 동작에는 디버깅 포트가 없다.
호스트 공식 검사에는 CLI·실행기·현재 NSIS·웹 배포 빌드와 7-Zip이 필요하다.
Windows는 현재 NSIS에서 추출한 실행 파일로 측정한다. `LEAFCANVAS_DESKTOP_EXE`를
지정하면 같은 실행 파일이거나 NSIS 표식만 다른 번들 직전 빌드인지 확인한다.
실행 전후의 산출물 전체 해시는 `target/phase18-perf-artifacts.json`에 기록한다.
이 파일의 `verified`는 해시 대조 결과이며 예산 판정은 성능 표에 있다.
같은 실행 파일로 13쪽 PDF만 다시 계측하려면 `cargo run --release -p xtask -- local-samples --perf-host pdf`를 사용합니다. 이전에 확인한 추출 실행 파일을 `LEAFCANVAS_DESKTOP_EXE`에 지정합니다. 시간과 제한된 실패 단계는 `target/phase18-pdf-perf.json`에 기록합니다.
`Measure-HostView.ps1`·`Measure-Operation.ps1`은 내부 보조기다. 샘플은 반드시
가림 `xtask local-samples` 경로를 통해서만 전달하며, 스크립트를 샘플에 직접
실행하지 않는다. 결과는 숫자만 남고 화면·본문·DOM·미디어를 출력하지 않는다.
첫 시트는 공용 UI의 `lc-open-first-sheet` performance.measure, 빈 화면은
실행 직전부터 공용 헤더와 두 번의 rAF 관찰까지 잰다. 빈 화면 값에는 CDP
연결 지연도 포함돼 더 엄격하다. 600획 펜 지연·100획 생성은 v1.1 보류다.
앱 하위 WebView2 프로세스의 최대 작업 집합 합계는 별도 기록하며 Rust 예산에
합산하지 않는다. 이 값은 동시 순간 메모리보다 보수적인 기록이다.

보고서는 `docs/verification/perf-<날짜>.md`, 기계 결과는 Git 제외
`target/phase18-{local-perf,host-perf,perf}.json`이다. PDF 시간 행은 기록용이며
필수10개의 C9를 대신하지 않는다. GUI 수용과 사용자 C10·C11을 확인하기
전에는 Phase18 또는 v1 완료로 표시하지 않는다.

고지 생성/확인: `cargo run -p xtask -- licenses [--check]`.
손상 입력 자원 검사: `pwsh -NoProfile -File scripts/Test-Hardening.ps1`.
`local-samples --functional` 전체 성공 후 `scripts/Update-RequiredChecklist.ps1`로 SHA별
점검표를 갱신한다. 고지 원문을 보완한 뒤에는 NSIS를 다시 묶고
`Check-CleanProduct.ps1 -Installer <설치파일> -ArchiveTool <7z.exe>`로 확인한다.
이 검사는 설치물의 파일 목록, 고지 해시 및 현재 실행 파일에서 유일한 Tauri
NSIS 묶음 표식3바이트만 바꾼 예상 파일의 전체 바이트를 비교한다.

Phase18 재시도에서 창 없는 예산은 전부 통과했다(SVG243.24ms). `perf`는
GUI4행이 미검증이면 계속 종료1이다. PDF 필수10개 전체의 두 방식 생성·쪽 수·
임시 폴더 정리까지 성공해야 `target/phase18-pdf-required.json`을 작성한다.
실패 또는 건너뜀은 이전 성공 기록을 초기화한다. 점검표는 학습지별 SHA·쪽 수와
현재 NSIS 실행 파일의 SHA-256이 맞는 전체 성공을 C9에 반영한다. 집계 회귀는 `pwsh -NoProfile -File tests/Phase18.ps1`.

**호스트 검증 결과 (2026-11-25 저녁, 지휘자):** 위 명령을 이 PC에서 모두 실행해 통과했다.
`perf --host` 종료0(웹 첫 시트1013.4ms·빈 창1367.17ms·데스크톱 첫 시트107.8ms·
Rust 메모리50,425,856바이트), Test-Pdf 16건+출력 보존, 필수10개 C9, 합성 GUI 편집·저장
L1–L3. 처음 실패하던 웹 열기(6.6초)는 워커 블록 캐시(`crates/lc-wasm/src/cache.rs`)로,
손상 입력 `--export-pdf`의 종료 코드0은 `pdf::AUTO_SUCCESS`로 고쳤다. 빈 창 측정은
준비 실행의 WebView2 프로필을 이어 쓴다(새 프로필이면 약1520ms). 자세한 것은 progress.md.
