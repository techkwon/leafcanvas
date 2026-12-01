# 웹 뷰어·편집기 개발

Node 24와 Rust stable을 사용합니다. 스프레드시트는 편집·저장하며 문서·발표는 읽기 전용입니다. 모든 파일 처리는 로컬 워커에서 수행합니다. 정적 앱 자원만 같은 출처에서 읽고, Vite의 HMR 연결도 끕니다.

학습지를 연 뒤 **편집본 저장**을 누르면 브라우저가 별도 이름으로 사본을 내려받습니다. 내려받은 편집본을 확인하고 안내의 **다운로드 확인**을 누릅니다. 확인 전에는 변경 내용 보호가 유지됩니다. 저장하지 않은 변경이 있으면 파일을 바꿀 때 확인창이 나타납니다. 시트 사이를 이동하기 전에 입력 중인 글은 **반영**으로 확정합니다. 인쇄 또는 PDF 출력은 앱의 **인쇄 · PDF**를 사용합니다.

```powershell
$env:CARGO_BUILD_JOBS = 4
$env:RUSTUP_TOOLCHAIN = 'stable'
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.105 --locked --root target/tools
pwsh -NoProfile -File scripts/Build-Web.ps1
npm --prefix apps/ui ci --ignore-scripts
npm --prefix apps/ui run build
npm --prefix apps/ui run test
cargo build --release -p lc-cli
node apps/ui/scripts/check-wasm.mjs
npm --prefix apps/ui run dev
```

`http://127.0.0.1:5173/`에서 파일을 고릅니다. `fixtures/synthetic/media.numbers`는 그리기 객체 13개·시트 1개, `legacy-model.numbers`는 7개·시트 2개, `estimated.pages`와 `estimated.key`는 각각 5개·시트 3개입니다. 추정 문서에는 미리보기 시트가 포함됩니다. 개발 서버에서 이 자료를 직접 열고 CLI `info --json --redact`와 비교하는 수용 검사는 별도입니다. `check-wasm.mjs`의 Node 범위 읽기 대역은 실제 브라우저·워커 검사를 대신하지 않습니다.

실제 브라우저 수용 검사는 `scripts/check-browser.mjs`의 `checkBrowser(task)`입니다. 개발 서버와 배포 빌드에서 모두 사용할 수 있습니다. 배포 빌드를 확인할 때는 `apps/ui`에서 `node node_modules/vite/bin/vite.js preview --host 127.0.0.1 --port 5173 --strictPort`를 실행합니다. 설치된 ego-browser의 `skill` 안내를 따라 아래 코드를 실행하고, 별도 호출에서 `await task.finish({keep:[]})`로 정리합니다.

```javascript
const task = await taskSpace('leafcanvas 웹 뷰어 검증');
const {checkBrowser} = await import('file:///<저장소 경로>/apps/ui/scripts/check-browser.mjs');
await checkBrowser(task);
```

현재·구형·두 추정 문서를 실제 파일 입력과 워커로 열어 CLI 객체 수, 전체 시트 탭, 추정 표시, 확대·키보드 이동, 정보 창, 손상 안내, 외부 자원 요청 없음을 검사합니다. 결과와 합성 화면은 Git 제외 `target/phase14-browser/`에 저장합니다. 2026-11-25 재시도에서 합성4개 전체를 통과했습니다. 별도로 독자 작성 TIFF·PDF의 브라우저 변환·캔버스 크기와 픽셀도 확인했습니다.

`generated/`, `node_modules/`, `dist/`는 Git에서 제외합니다. 생성된 WASM과 바인딩을 직접 편집하지 않습니다. 코어와 코덱은 서로 다른 모듈이며 TIFF가 화면에 들어올 때 코덱을 불러옵니다. PDF는 필요할 때 pdf.js를 불러와 첫 페이지를 캔버스에 그립니다. 분류용 fixture의 PDF·TIFF·동영상은 일부러 해독할 수 없는 최소 바이트도 포함하므로 해당 항목에는 오류 안내가 나옵니다. HEIF·JP2는 해독하지 않습니다. 글꼴은 포함하지 않으며 PDF 글꼴도 시스템 대체·경로 렌더링을 사용합니다.

`build`는 TypeScript, Vite, gzip 크기 예산과 잠금 파일의 전체 JS 의존성 라이선스를 검사합니다. 예산은 코어 650,000바이트, 코덱 400,000바이트, 초기 JS 200,000바이트입니다. PDF 모듈과 워커, 지연 코덱은 초기 JS에서 제외합니다. `test`는 좌표 변환, 로컬 미디어 범위, 활성 SVG·외부 주소 차단, 자리 표시, URL 수명을 검사합니다. `check-wasm.mjs`는 생성된 실제 WASM의 API·CLI 개수 일치·TIFF 크기/픽셀을 검사합니다.

웹 배포 폴더 `dist`에는 저장소에서 생성한 통합 고지 `THIRD_PARTY_LICENSES.md`가 들어갑니다. 고지를 갱신하거나 확인하려면 저장소 루트에서 `cargo run -p xtask -- licenses` 또는 `cargo run -p xtask -- licenses --check`를 실행합니다.

시트 교체·파일 재열기는 워커와 객체 URL을 정리합니다. 웹 비디오 주소는 자동으로 열지 않습니다. 사용자가 주소 복사 또는 확인 후 링크 열기를 선택합니다. 광고·추적·계정·자동 갱신·업로드 기능은 없습니다. 배포 설정은 추가하지 않습니다.

실제 `samples/` 파일은 이 개발·브라우저 검사에 사용하지 않습니다. 기존 가림 `xtask local-samples`만 사용합니다.

Copyright (c) 2026 techkwon. MIT 또는 Apache-2.0 라이선스로 배포합니다(`LICENSE-MIT`, `LICENSE-APACHE`).


Phase 15 편집 검사는 `scripts/check-edit-browser.mjs`의 `suite(task, kind)`입니다.
`kind`는 `text`, `tables`, `images`, `legacy`, `refusals`입니다. 앞의 4개는 실제 UI로
편집하고 내려받은 편집본과 `ops.json`을 release CLI의 `verify --expect --json`으로
검증합니다. `refusals`는 잠금·그룹·읽기 전용·실패한 최소 생성 경로 표시를 검사합니다.
검사할 때는 직접 작성한 PNG 한 장을 `target/phase15-browser/pixel.png`에 준비합니다.
실제 샘플은 이 검사에 쓰지 않습니다. 브라우저의 편집본 내려받기와 다시 열기를 검사합니다.

```javascript
const task = await taskSpace('leafcanvas 웹 편집 검증');
const {suite} = await import('file:///<저장소 경로>/apps/ui/scripts/check-edit-browser.mjs');
await suite(task, 'text'); // 다음 호출도 같은 task 공간을 사용
```

선택 후 끌기·크기 손잡이·Delete, 글의 제자리 입력과 명시적인 서식 합치기,
셀 입력과 컨트롤, 글상자 및 PNG/JPEG 그림 넣기를 지원합니다. 그림은 파일 고르기·붙여
넣기·끌어다 놓기로 넣습니다. 실행 취소·다시 실행은 메모리에만 있고, 편집 기록을
`ops.json`으로 내보낼 수 있습니다. 새 펜 입력과 지연 측정은 사용자 결정으로 v1.1 보류입니다.

`lc-wasm::Editor`는 원본과 전체 연산 기록으로 저장 계획을 재생합니다. 변경되지 않은
미디어는 원본 File 범위로 읽고, 새/압축 미디어만 워커 바이트 경로를 씁니다. 구형 XML의
논리 ID 대응표는 추가·삭제 후에도 이전 선택 대상과 기록이 같은 객체를 가리키게 합니다.
실패한 편집은 기록에 들어가지 않으며 문서 교체 뒤 늦은 그림/저장 작업은 취소합니다.

최소 구성 추가는 실제 앱 L4 실패로 차단됐습니다. 적격 본이 없으면 삽입 단추를 끄고
`no-safe-exemplar`의 한국어 이유를 표시합니다. 다른 시트의 본과 글 도형을 이용하는
새 복제 경로는 “시험 중”입니다. 필수 `sample-05`의 새 글상자 복제는 L1–L3만
통과했으며 실제 앱에서 다시 여는 확인이 필요합니다. 자세한 쓰기 상태는
`docs/format/write-safety.md`와 E-0018을 따릅니다.


Phase17: 문서를 연 뒤 ‘인쇄 크기’에서 ‘A4에 맞춤’ 또는 ‘원래 크기’를 고르고
‘인쇄 · PDF로 저장’을 누른다(Ctrl+P도 같은 준비 경로). 모든 시트를 한 쪽씩
준비하고 이미지·글꼴 로딩이 끝나면 브라우저 인쇄 창을 연다. 브라우저에서
‘PDF로 저장’을 고르며 여백 없음·머리글/바닥글 끄기·배경 그래픽 켜기를 확인한다.
원래 크기는 시트별 CSS named page를 지원하는 Chromium 계열에서 확인해야 한다.
브라우저 메뉴에서 직접 인쇄하면 비동기 미디어 준비를 기다릴 수 없으므로 앱 단추를 쓴다.
인쇄 중에는 편집을 잠시 막으며 창을 닫으면 준비한 DOM·객체 URL을 정리한다.
300dpi PDF 이미지에는 기존 4096px/16M픽셀 상한이 적용된다. TIFF는 원본 해상도를
사용하고 HEIF·진짜 JP2는 계속 자리 표시다. 글꼴을 묶지 않으며 서버 전송은 없다.
자동 검사는 `npm --prefix apps/ui run test`의 `print.test.ts`다. 실제 인쇄 창과
완성 PDF의 시각적 품질은 호스트에서 확인해야 한다.
