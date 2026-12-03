---
name: leafcanvas
description: >-
  leafcanvas CLI로 Apple Numbers(.numbers) 학습지를 살펴보고(info·text), 시트를 SVG로 내보내고,
  글상자·도형의 글, 표 칸, 체크박스·별점 같은 셀 컨트롤, 객체 위치·크기를 고쳐 새 .numbers 파일로
  저장한 뒤 verify로 검증하는 스킬. .pages·.key는 보기(정보·글 추출·내보내기)만 된다.
  사용자가 .numbers/.pages/.key 파일을 열어 보거나, 글을 뽑거나, 이미지로 내보내거나, 학습지 글·칸을
  고쳐 달라고 할 때 사용한다. Use when inspecting, extracting text from, exporting to SVG, or editing
  .numbers worksheets (view-only for .pages/.key). Windows only.
license: MIT OR Apache-2.0
compatibility: >-
  Windows only (leafcanvas CLI is Windows x64). Needs PowerShell 7 (pwsh) or Windows PowerShell 5.1.
  First use downloads the CLI from GitHub releases (network) into %LOCALAPPDATA%\leafcanvas\cli.
metadata:
  version: "0.1.0"
  cli: "leafcanvas 0.1.0"
  homepage: "https://github.com/techkwon/leafcanvas"
---

# leafcanvas

`leafcanvas`는 `.numbers` 학습지를 명령줄에서 읽고 고치는 독립 오픈소스 도구다(Apple과 제휴 없음).
인터넷을 쓰지 않고 파일을 기기 안에서만 처리한다. 이 스킬은 Claude Code·Codex·Antigravity에서 똑같이 쓴다.

## 1. 실행 파일 준비 (Windows 전용)

1. 이 스킬 폴더의 스크립트를 실행해 실행 파일 경로를 얻는다. 어느 셸에서든 이 형태가 가장 안전하다.

   ```
   pwsh -NoProfile -File "<이 스킬 폴더>/scripts/Get-LeafcanvasCli.ps1"
   ```

   `pwsh`가 없으면 `powershell -NoProfile -ExecutionPolicy Bypass -File "<같은 경로>"`로 실행한다.

   출력된 경로(예: `C:\Users\<사용자>\AppData\Local\leafcanvas\cli\0.1.0\leafcanvas.exe`)를 이후 명령에
   **그대로 적어서** 쓴다. bash 같은 다른 셸에서 `pwsh -Command "$lc = ..."`처럼 PowerShell 변수를
   넘기면 `$`가 먼저 해석돼 깨지기 쉽다. PowerShell 안에서 직접 작업할 때만 아래처럼 변수를 쓴다.

   ```powershell
   $lc = & "<이 스킬 폴더>/scripts/Get-LeafcanvasCli.ps1"
   & $lc --version
   ```

   - 찾는 순서: 환경 변수 `LEAFCANVAS_CLI` → `PATH`의 `leafcanvas` → 내려받아 둔 사본
     (`%LOCALAPPDATA%\leafcanvas\cli\<버전>\leafcanvas.exe`) → GitHub 릴리스에서 내려받기.
     앞의 두 곳은 이 스킬이 맞춘 버전(`metadata.cli`)과 정확히 같을 때만 쓴다.
   - 내려받은 zip은 해시를 대조하고 다르면 멈춘다. 이 스킬이 맞춘 버전(`metadata.cli`)은 스크립트에 고정한
     SHA-256과 대조하고, 그 밖의 버전(`-Version`)은 릴리스의 `SHA256SUMS.txt`와만 대조한다.
   - 내려받기·압축 풀기는 설치 폴더 안에서 하므로 그 폴더만 쓸 수 있으면 된다. 샌드박스가
     `%LOCALAPPDATA%` 쓰기를 막으면 `-InstallRoot <작업 폴더 안의 폴더>`를 붙인다.
   - 표준 출력은 실행 파일의 전체 경로 한 줄이다(안내 문구는 표준 오류로 나온다).
     다른 셸에서는 `pwsh -NoProfile -File <스크립트>`(없으면 `powershell -NoProfile -ExecutionPolicy Bypass -File`)로 실행해 경로를 받는다.
   - 학교망 등에서 GitHub 내려받기가 막히면 사용자에게 릴리스 페이지
     (https://github.com/techkwon/leafcanvas/releases)에서 `leafcanvas-cli-<버전>-windows-x64.zip`과
     `SHA256SUMS.txt`를 브라우저로 한 폴더에 받아 달라고 한 뒤 `-SourceDir <그 폴더>`를 붙여 다시 실행한다.
   - 한글 출력이 깨져 보이면 같은 명령 앞에 `[Console]::OutputEncoding = [Text.Encoding]::UTF8;`를 붙여
     PowerShell에서 실행한다. CLI는 UTF-8로 출력한다.
2. 서명하지 않은 실행 파일이라 백신이 처음 실행을 붙잡을 수 있다. 막히면 사용자에게 알리고 멈춘다.
   보안 프로그램 설정을 바꾸거나 우회하지 않는다.
3. Windows가 아니면 CLI는 없다. 웹 버전 https://techkwon.github.io/leafcanvas/ 을 안내한다.

## 2. 꼭 지킬 것

- **원본을 덮어쓰지 않는다.** 편집은 항상 `-o <새 경로>`로 저장한다. CLI는 `-o`에 이미 있는 파일을
  주면 묻지 않고 덮어쓰므로, `edit` 직전에 매번 확인한다.
  - 출력 경로가 원본과 다른 파일인지(전체 경로로 바꿔 대소문자 무시하고 비교)
  - 출력 경로에 파일이 아직 없는지(PowerShell `Test-Path`)
  - 있으면 `학습지-수정본-2.numbers`처럼 번호를 붙여 새 이름을 고른다.
  `--in-place`는 사용자가 분명히 원본 덮어쓰기를 요청했을 때만 쓴다.
- **편집 뒤에는 반드시 `verify --expect`로 검증한다.** 결과가 L1·L2·L3 모두 `true`가 아니면
  편집본을 쓰지 말라고 보고한다.
- 편집본이 Apple Numbers에서 그대로 열리는지(L4)는 CLI가 확인하지 못한다. 결과 보고에 이 점을 적는다.
- `.pages`·`.key`는 편집하지 않는다(`kind-read-only`로 거부된다).
- 학생 이름·성적 같은 개인정보가 든 문서의 글을 외부 서비스나 다른 AI로 보내지 않는다.
- 미지원: 수식 다시 계산, 차트 편집, 새 펜 그리기, 숫자·날짜 셀 값 쓰기. HEIF 등 일부 그림은 자리 표시로 나온다.

## 3. 작업 흐름

1. **살펴보기**: `& $lc info <파일> --json` — 문서 종류, 시트 목록(시트 `객체ID`와 `그리기목록`),
   객체 수, `미지원` 목록을 본다. 본문 글은 출력하지 않는다.
2. **글 찾기**: `& $lc text <파일> --json` — `글목록`의 각 항목에 `객체ID`, `글`, `시트번호`,
   `편집등급`이 있다. 표 칸이면 `행번호`·`열번호`(**1부터**)도 있다.
3. **연산 작성**: 고칠 내용을 JSON 배열 파일로 쓴다. 형식은 [references/edit-ops.md](references/edit-ops.md).
   UTF-8(BOM 없이)로 저장한다.
4. **저장**: `& $lc edit <원본> -o <새 경로> --ops <연산.json> --json`
5. **검증**: `& $lc verify <원본> <새 경로> --expect <연산.json> --json`
6. **눈으로 확인(선택)**: `& $lc export <새 경로> --sheet all --format svg -o <빈 폴더> --media embed`
   로 시트 SVG를 만들어 열어 본다. 같은 폴더를 다시 쓰면 기존 파일 보호로 실패하므로 새 폴더를 쓴다.

빠른 확인용으로 한 가지 편집은 연산 파일 없이도 된다(아래 두 줄은 서로 다른 예이며, 각각 다른 새 파일에 저장한다).

```powershell
& $lc edit 학습지.numbers -o 학습지-글수정.numbers --set-text 101 "새 글"
& $lc edit 학습지.numbers -o 학습지-이동.numbers --move 101 10 0
```

이 방식은 `verify`에 넘길 연산 파일이 없어 L2·L3를 검사할 수 없다. 사용자에게 줄 결과물은 여러 편집을
**연산 파일 하나**에 모아 4·5단계(`edit --ops`, `verify --expect`)로 만든다.

## 4. 명령 요약

| 명령 | 쓰는 때 | 예 |
|---|---|---|
| `info <파일> [--json]` | 구조·시트·미지원 요소 | `info a.numbers --json` |
| `text <파일> [--sheet N] [--json]` | 글상자·도형·표의 글 추출 | `text a.numbers --sheet 1 --json` |
| `export <파일> --sheet <N\|all> --format svg -o <폴더> [--media none\|link\|embed]` | 시트를 SVG로 | `export a.numbers --sheet all --format svg -o out --media embed` |
| `edit <입력> -o <출력> (--ops f \| --move ID dx dy \| --set-text ID 글) [--collapse-runs] [--json]` | 편집해 새 파일로 저장 | 위 3절 |
| `verify <원본> <저장본> [--expect f] [--json]` | 저장본 검증 | 위 3절 |
| `media-check <파일> [--json]` | 그림·동영상 종류와 표시 가능 여부 | `media-check a.numbers --json` |
| `help <명령>` | 명령별 도움말 | `help edit` |

시트 번호(`--sheet`)는 1부터다. `.pages`·`.key`는 `info`·`text`·`export`만 쓴다.
zip으로 한 번 더 묶여 내려온 문서(iCloud 웹에서 받은 파일 등)도 그대로 연다. 저장은 일반 `.numbers`로 한다.

## 5. 편집 대상 고르기

- `text`의 `편집등급`으로 글을 고칠 수 있는지 판단한다.
  - `단일 서식`: 그대로 `SetText`.
  - `서식 합치기 가능`: 서식이 여러 개 섞여 있다. 사용자에게 서식이 첫 서식 하나로 합쳐진다고 알리고
    동의하면 `"collapse_runs": true`(명령줄은 `--collapse-runs`).
  - `내용 편집 불가`: 링크·필드 등이 있어 고칠 수 없다.
  - `표 셀`: `SetCell`로 고친다.
- **표 칸 번호 주의**: `text`가 보여 주는 `행번호`·`열번호`는 1부터, `SetCell`·`SetCellControl`의
  `row`·`col`은 **0부터**다. 1씩 빼서 쓴다. `table`에는 `text`의 `객체ID`(표 객체)를 넣는다.
- 잠긴 객체는 `locked`로 거부된다. 사용자가 원하면 `SetLocked false` → 편집 → `SetLocked true` 순서로
  같은 연산 파일에 넣어 원래 잠금 상태를 지킨다.
- 그룹 안의 객체는 따로 옮길 수 없다(`group-child`). 그룹 전체를 옮긴다.

## 6. 종료 코드와 거부 코드

| 종료 코드 | 뜻 |
|---|---|
| 0 | 성공 |
| 2 | 사용법 오류(옵션·인자 확인) |
| 3 | 지원하지 않는 형식 |
| 4 | 손상된 파일 또는 읽기 오류 |
| 5 | 편집 거부 또는 검증 실패(`verify`의 L1~L3 중 실패) |

`--json`을 주면 거부 때 `{"오류":…,"코드":…,"종료코드":5}`가 나온다. 자주 보는 코드:

| 코드 | 뜻과 대처 |
|---|---|
| `kind-read-only` | `.pages`·`.key`는 편집하지 않는다 |
| `locked` | 잠긴 객체. 5절의 잠금 해제·재잠금 순서 |
| `group-child` | 그룹 안 객체. 그룹 전체를 대상으로 |
| `mixed-run` | 섞인 서식. 동의를 받아 `collapse_runs` |
| `locked-content` | 링크·필드가 든 글이나 서식 글 셀. 고칠 수 없다 |
| `formula-cell` | 수식 칸. 쓰지 않는다 |
| `out-of-domain` | 값이 허용 범위 밖(별점 0~5, 팝업 선택지 번호 등) |
| `no-evidence` | 안전하다는 근거가 없는 편집(숫자 셀 쓰기, 그룹 크기 변경 등). 다른 방법을 찾지 말고 사용자에게 알린다 |
| `no-safe-exemplar` | 이 문서에는 본뜰 같은 종류 객체가 없어 글상자·그림 추가를 못 한다 |
| `invalid-image` | PNG·JPEG가 아니거나 너무 큰 그림 |

거부를 우회하려고 파일을 직접 고치거나 다른 도구로 내부 구조를 바꾸지 않는다.

## 7. 결과 보고

사용자에게 다음을 짧게 알린다.

- 만든 파일의 전체 경로와 원본이 그대로라는 것
- 적용한 연산 수와 `verify` 결과(L1·L2·L3)
- Apple Numbers에서 열리는지는 확인하지 않았다는 것(직접 열어 보라고 안내)
- 거부된 연산이 있으면 그 코드와 이유
