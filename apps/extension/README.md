# 브라우저 확장 (Manifest V3)

웹 앱을 확장 안에 그대로 넣은 것입니다. 도구 모음의 leafcanvas 단추를 누르면 앱 화면이 새 탭으로 열리고, 이미 열려 있으면 그 탭으로 옮겨 갑니다. 파일은 앱의 **파일 열기** 단추나 끌어다 놓기로 엽니다.

Chrome 웹 스토어, Microsoft Edge 추가 기능, 네이버 웨일 스토어에 같은 묶음을 냅니다.

## 들어 있는 것

| 파일 | 하는 일 |
|---|---|
| `manifest.json` | 확장 설명서. 권한 없음, 확장 페이지 CSP `script-src 'self' 'wasm-unsafe-eval'; object-src 'self'` |
| `background.js` | 단추를 누르면 앱 탭을 열거나 이미 열린 탭을 앞으로 가져옴 |
| `_locales/ko`, `_locales/en` | 이름·설명·단추 글(기본 한국어) |
| `icons/` | 16·32·48·128px 아이콘. `Generate-Icons.ps1`이 프로젝트 아이콘 그림으로 그림 |

웹 앱 자체(`app/` 아래 `index.html`, `assets/`, `cmaps/`, 고지)는 묶을 때 웹 빌드 폴더에서 복사합니다. 이 폴더에는 넣지 않습니다.

## 묶기

```powershell
# 웹 빌드가 먼저 있어야 합니다(apps/ui/README.md).
pwsh -NoProfile -File scripts/Build-Extension.ps1
# 다른 웹 빌드 폴더와 결과 경로를 줄 때
pwsh -NoProfile -File scripts/Build-Extension.ps1 -Dist <웹 빌드 폴더> -Output target/extension/leafcanvas-extension-<버전>.zip
```

- 버전은 `apps/desktop/src-tauri/tauri.conf.json`의 version을 묶음에만 넣습니다. 이 폴더의 `manifest.json` 버전은 손으로 맞춰 두면 압축을 풀지 않은 채 불러올 때도 같게 보입니다.
- 결과 zip이 이미 있으면 덮어쓰지 않고 멈춥니다.
- 펼친 폴더는 `target/extension-stage-<번호>`에 남습니다. 브라우저의 "압축해제된 확장 프로그램 로드"로 이 폴더를 불러 시험할 수 있습니다.

## 아이콘 다시 그리기

```powershell
pwsh -NoProfile -File apps/extension/Generate-Icons.ps1
```

내려받은 그림은 쓰지 않습니다. 데스크톱 앱 아이콘과 같은 도형을 System.Drawing으로 그립니다.

## 지킬 것

- 확장 코드에서 네트워크 API(fetch, XMLHttpRequest, WebSocket 등)를 쓰지 않습니다. 묶기 스크립트가 검사합니다.
- 권한(`permissions`, `host_permissions`), 콘텐츠 스크립트를 넣지 않습니다. 넣으면 묶기 스크립트가 멈춥니다. 넣어야 하면 먼저 `docs/store/extension.md`의 권한 설명과 개인정보 답변을 고칩니다.
- 확장 이름에 다른 회사의 제품 이름을 넣지 않습니다.

스토어 제출 정보는 `docs/store/extension.md`에 있습니다.
