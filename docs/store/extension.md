# 브라우저 확장 등록 정보

작성: 2026-12-01. Chrome 웹 스토어, Microsoft Edge 추가 기능, 네이버 웨일 스토어에 낼 Manifest V3 확장의 묶는 법과 제출 칸에 넣을 글을 모았다. 확장 소스는 `apps/extension/`(설명은 그 폴더의 README.md), Microsoft Store 앱 정보는 [listing.md](listing.md)에 있다.

## 1. 무엇인가

웹 앱(https://techkwon.github.io/leafcanvas/ 와 같은 빌드)을 확장 안에 통째로 넣었다. 원격 코드가 없고 인터넷 없이도 돈다.

- 도구 모음 단추 → 앱 화면(`app/index.html`)을 새 탭으로 연다. 이미 열려 있으면 그 탭을 앞으로 가져온다.
- 파일은 앱 안의 **파일 열기** 단추나 끌어다 놓기로 연다.
- 콘텐츠 스크립트, 호스트 권한, 네트워크 사용, 링크 오른쪽 클릭 메뉴는 없다(v1).

## 2. 묶기

```powershell
# 1) 웹 빌드(apps/ui/README.md). 이미 검증한 빌드 폴더가 있으면 그것을 -Dist로 준다.
# 2) 확장 zip
pwsh -NoProfile -File scripts/Build-Extension.ps1 -Dist <웹 빌드 폴더> -Output target/extension/leafcanvas-extension-<버전>.zip
```

스크립트가 하는 일:

1. `target/extension-stage-<번호>`에 새 폴더를 만들고 `manifest.json`, `background.js`, `_locales/`, `icons/`를 맨 위에, 웹 빌드를 `app/` 아래에 복사한다(Vite의 `.vite/` 폴더는 뺀다).
2. 버전을 `apps/desktop/src-tauri/tauri.conf.json`에서 가져와 확장 버전 형식(숫자 1~4개, 각 0~65535)으로 넣는다.
3. 검사: manifest가 올바른 JSON이고 필수 키가 있는지, 권한·호스트 권한·콘텐츠 스크립트가 없는지, CSP가 정한 값인지, 아이콘 크기, 언어별 메시지(설명 132자 이하, 이름에 다른 회사 제품 이름 없음), 허용 확장자만 있는지(`.html .js .mjs .css .wasm .json .png .webp .bcmap .md .txt`), 소스 맵·숨김 파일·밑줄로 시작하는 이름이 없는지, 합계 20MB 미만인지, `index.html`이 상대 경로만 쓰고 인라인 스크립트·스타일이 없는지, `background.js`에 네트워크 API가 없는지.
4. zip을 만든다. 항목 이름은 `/`, `manifest.json`은 맨 위, 이름순·고정 시각이라 같은 입력이면 같은 해시가 나온다. 결과 파일이 이미 있으면 덮어쓰지 않는다.
5. zip 경로, 크기, SHA-256을 출력한다.

2026-12-01 결과(웹 빌드 `target/functionality/release-oss2-20261201/candidate/dist`):

| 항목 | 값 |
|---|---|
| zip | `target/extension/leafcanvas-extension-0.1.0.zip` |
| 크기 | 3,267,762바이트(펼치면 8,484,843바이트, 파일 193개) |
| SHA-256 | `EB83826BCC42CB15FC529F3B1D97901DA2B3A576976B999F823E99900040EBD9` |

스토어 버전은 올릴 때마다 커져야 한다. 첫 제출을 1.0.0으로 할지는 결정이 필요하다(지금 데스크톱 버전은 0.1.0).

## 3. 권한

| 권한 | 쓰는가 | 이유 |
|---|---|---|
| `permissions` | 없음 | — |
| `host_permissions` | 없음 | 웹 페이지를 읽거나 바꾸지 않는다 |
| 콘텐츠 스크립트 | 없음 | — |
| `tabs` | 없음 | 새 탭 열기(`tabs.create`)와 탭 앞으로 가져오기(`tabs.update`, `windows.update`)는 권한 없이 된다. 이미 열린 앱 탭은 `runtime.getContexts`(Chrome 116 이상)로 찾는데, 이 함수는 확장 자신의 페이지만 보여 주므로 권한이 필요 없다 |
| `downloads` | 없음 | 편집본 저장은 앱이 브라우저 기본 내려받기로 한다 |

`minimum_chrome_version`은 `runtime.getContexts` 때문에 116이다.

### CSP와 `wasm-unsafe-eval`

확장 페이지 CSP: `script-src 'self' 'wasm-unsafe-eval'; object-src 'self'`

- 파일 해석 코드는 Rust로 만든 WebAssembly 모듈 두 개(`app/assets/*.wasm`)이고 확장 안에 들어 있다. 브라우저가 이 모듈을 컴파일하려면 `wasm-unsafe-eval`이 필요하다. 문자열 `eval`이나 원격 스크립트는 허용하지 않는다.
- 웹 앱의 `index.html`에 있는 더 엄격한 CSP 메타 태그(`default-src 'none'; connect-src 'self'; font-src 'none'` 등)는 **그대로 둔다.** 확장 페이지에서는 두 정책이 함께 걸려 더 좁은 쪽이 이긴다. 앱은 blob: 워커를 만들지 않고(워커는 모두 확장 안의 파일), 인라인 `<script>`·`<style>`·`style=""`도 없으며, 화면 스타일은 DOM 속성으로 바꾸므로 막히지 않는다. 확장 CSP는 style-src를 따로 좁히지 않으므로 메타 태그의 `'unsafe-inline'` 스타일 허용은 영향이 없다. 아래 시험에서 CSP 위반 0건을 확인했다.

## 4. 단일 목적 설명

> leafcanvas는 학습지 파일(.numbers)을 브라우저 탭에서 열어 보고 고쳐 새 파일로 저장하는 도구 하나만 제공합니다. .pages와 .key 파일은 보기만 합니다. 도구 모음 단추는 이 편집기 화면을 여는 일만 합니다.

영어:

> leafcanvas has a single purpose: open, view and edit worksheet files (.numbers) in a browser tab and save the edited copy as a new file; .pages and .key files are view-only. The toolbar button only opens this editor page.

## 5. 원격 코드

> 원격 코드를 쓰지 않습니다. 모든 스크립트와 WebAssembly 모듈은 확장 묶음 안에 있습니다.
> (No, I am not using remote code. All JavaScript and WebAssembly ship inside the package.)

## 6. 개인정보 답변

| 질문 | 답 |
|---|---|
| 수집하는 사용자 데이터 | 없음. 모든 항목(개인 식별 정보, 건강, 금융, 인증, 개인 통신, 위치, 웹 기록, 사용자 활동, 웹사이트 콘텐츠)에 표시하지 않는다 |
| 파일 처리 | 사용자가 고른 파일은 탭 안에서만 읽고 처리한다. 어디에도 보내지 않는다(확장에 네트워크 기능이 없다) |
| 저장 | 확장 저장소(chrome.storage), 쿠키를 쓰지 않는다. 편집본은 사용자가 내려받을 때만 기기에 저장된다 |
| 판매·양도 | 하지 않는다 |
| 목적 외 사용 | 하지 않는다 |
| 신용도 판단·대출 목적 사용 | 하지 않는다 |
| 개인정보 처리방침 주소 | https://techkwon.github.io/leafcanvas/privacy.html |

세 가지 확인 항목(제3자에게 판매하지 않음, 단일 목적과 무관한 용도로 쓰지 않음, 신용도 판단에 쓰지 않음)에 모두 체크한다.

## 7. 소개 글 초안

**이름**: leafcanvas (다른 회사의 제품 이름을 넣지 않는다)

**짧은 설명**(manifest와 같음, 132자 이하)

- 한국어: 학습지(.numbers)를 브라우저 안에서 열고 고치는 오픈소스 도구입니다. .pages·.key는 보기만 됩니다. 파일은 기기 밖으로 나가지 않습니다.
- 영어: Open and edit .numbers worksheets in your browser; view .pages and .key. Open source. Your files never leave your device.

**자세한 설명**(한국어)

> leafcanvas는 학습지를 브라우저 탭에서 열고 편집하는 독립 오픈소스 교육용 도구입니다. 도구 모음의 leafcanvas 단추를 누르면 편집기 화면이 열립니다.
>
> Apple의 Numbers에서 쓰는 .numbers 파일을 열고, 지원하는 항목을 편집해 .numbers 형식으로 다시 저장할 수 있습니다. Pages의 .pages 파일과 Keynote의 .key 파일은 보기만 지원합니다.
>
> 할 수 있는 일
> • 시트를 넘기며 학습지 보기, 확대·축소·화면 이동
> • 글상자와 도형의 글 고치기, 표의 칸 고치기
> • 객체 옮기기·크기 바꾸기·삭제, 글상자와 그림 추가(문서에 따라)
> • 고친 문서를 새 .numbers 파일로 저장
> • 인쇄와 PDF 저장(A4 맞춤 또는 원래 크기)
>
> 안심하고 쓰세요
> • 파일은 브라우저 안에서만 처리합니다. 서버로 보내지 않습니다. 확장에는 네트워크 기능과 권한이 없습니다.
> • 광고, 사용 통계, 추적, 로그인이 없습니다.
>
> 미리 알아 두세요
> • 비공식·독립 구현입니다. 편집하기 전에 원본 파일을 따로 보관해 주세요.
> • 수식 계산, 차트 편집, 새 펜 그리기는 지원하지 않습니다.
> • .pages와 .key는 보기 전용이며 화면 구성이 원래 앱과 다를 수 있습니다.
> • 문서에 쓰인 글꼴이 기기에 없으면 비슷한 글꼴로 보입니다. HEIF 등 일부 그림은 자리 표시로 나옵니다.
>
> 소스: https://github.com/techkwon/leafcanvas (MIT 또는 Apache-2.0)
>
> Apple, Numbers, Pages, Keynote는 미국 및 기타 국가에서 등록된 Apple Inc.의 상표입니다. leafcanvas는 독립적으로 개발되었으며 Apple Inc.와 제휴 관계가 없고, Apple Inc.의 후원이나 승인을 받지 않았습니다.

화면 사진은 `fixtures/synthetic`의 합성 학습지나 권리가 있는 자료로만 찍는다. 출판사 학습지와 다른 회사 앱 화면은 넣지 않는다.

## 8. 확인한 것 (2026-12-01)

헤드리스 브라우저, 시험용 새 프로필(`target/extension-profile-<번호>`, 끝난 뒤 삭제)에서 펼친 폴더를 불러 CDP로 조작했다. 시험 스크립트는 저장소에 넣지 않았다(`target/extension-test/`).

| 브라우저 | 불러오기 | 결과 |
|---|---|---|
| Edge 159.0.4402.13 | `--load-extension` | 통과 |
| Chrome 158.0.8127.37 | `--load-extension`은 무시됨(Chrome 137부터). `--remote-debugging-pipe --enable-unsafe-extension-debugging` + CDP `Extensions.loadUnpacked` | 통과 |

두 브라우저 모두: 서비스 워커 시작·권한 없음 확인, 단추 처리 함수 `openApp()` 첫 호출에 앱 탭 생성·두 번째 호출에 같은 탭으로 이동(앱 탭 1개 유지), 앱 페이지 로드, `fixtures/synthetic/text.numbers`를 파일 입력으로 열어 `.stage svg [data-lc-id]` 4개·시트 탭 2개 표시, PDF 문자 대응표 읽기 200, PDF 모듈 워커 시작, CSP 위반 0건, 콘솔 오류 0건.

확인하지 못한 것: 실제 도구 모음 단추 클릭(헤드리스라 함수 직접 호출로 대신), 웨일 브라우저, 실제 PDF가 든 문서의 표시, 편집본 내려받기, 화면을 보고 하는 확인.

## 9. 스토어별 등록 절차

> **TODO** — 다른 사람이 각 스토어의 요구 사항(계정·등록비, 제출 칸, 화면 사진 크기, 심사 기간, 웨일 스토어 조건 등)을 조사해서 채운다.

### Chrome 웹 스토어

TODO

### Microsoft Edge 추가 기능

TODO

### 네이버 웨일 스토어

TODO

## 10. v1.1 후보

- 링크 오른쪽 클릭 메뉴 "leafcanvas로 열기": 웹 페이지의 .numbers 링크를 바로 연다. `contextMenus` 권한과 파일을 받아 올 호스트 권한, 네트워크 사용이 필요하다. 지금 약속("네트워크 없음")과 개인정보 답변을 바꿔야 하므로 v1에는 넣지 않는다.
- 내려받은 파일 바로 열기: `downloads` 권한이 필요하다.
- 운영체제 파일 연결(.numbers 더블클릭): 확장으로는 어렵다. 웹 앱의 File Handling API(PWA 설치)를 따로 검토한다.
- 128px 아이콘 여백: Chrome 웹 스토어는 128px 아이콘 안에 96px 그림과 투명 여백을 권한다. 지금 아이콘은 가장자리까지 채운 모양이다. 심사에서 문제가 되면 `apps/extension/Generate-Icons.ps1`에서 128px만 여백을 둔다.
