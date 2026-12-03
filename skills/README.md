# leafcanvas 에이전트 스킬

[leafcanvas CLI](https://github.com/techkwon/leafcanvas/releases)로 `.numbers` 학습지를 살펴보고, 글·표 칸을 고쳐
새 파일로 저장하고, 결과를 검증하는 AI 에이전트용 스킬입니다. `.pages`·`.key`는 보기만 됩니다.
같은 `SKILL.md` 형식을 쓰는 **Claude Code, OpenAI Codex, Google Antigravity(agy)** 에서 그대로 씁니다.

- 스킬 본문: [leafcanvas/SKILL.md](leafcanvas/SKILL.md)
- 편집 연산 형식: [leafcanvas/references/edit-ops.md](leafcanvas/references/edit-ops.md)
- CLI 준비 스크립트: [leafcanvas/scripts/Get-LeafcanvasCli.ps1](leafcanvas/scripts/Get-LeafcanvasCli.ps1)
  (CLI를 찾거나 GitHub 릴리스에서 내려받아 SHA-256을 확인)

CLI가 Windows용만 있으므로 이 스킬도 Windows에서만 동작합니다.

## 설치

저장소를 받은 뒤 PowerShell에서 실행합니다.

```powershell
pwsh -NoProfile -File skills/install.ps1
```

PowerShell 7(`pwsh`)이 없으면 `powershell -NoProfile -ExecutionPolicy Bypass -File skills/install.ps1`로 실행합니다.

| 에이전트 | 설치 위치 |
|---|---|
| Claude Code | `~/.claude/skills/leafcanvas` |
| Codex | `~/.codex/skills/leafcanvas` (`CODEX_HOME`이 있으면 그 아래 `skills`) |
| Antigravity | `~/.gemini/antigravity-cli/skills/leafcanvas`(CLI), `~/.gemini/antigravity/skills/leafcanvas`(편집기) |

- 한 곳만 설치: `-Agent claude`, `-Agent codex`, `-Agent antigravity`
- 새 판으로 바꾸기: `-Force` (다른 스킬은 건드리지 않습니다)
- 손으로 설치해도 됩니다. `skills/leafcanvas` 폴더를 위 위치에 통째로 복사하면 됩니다.
- 프로젝트 단위로 쓰려면 Claude Code는 프로젝트의 `.claude/skills/leafcanvas`에 복사합니다.

설치 뒤 새 대화를 열고 "학습지.numbers의 글을 보여 줘", "3번 칸 글을 바꿔서 새 파일로 저장해 줘"처럼 요청합니다.

## CLI 준비

스킬이 처음 쓰일 때 `Get-LeafcanvasCli.ps1`이 CLI를 `%LOCALAPPDATA%\leafcanvas\cli\<버전>`에 받아 둡니다.
학교망 등에서 GitHub 내려받기가 막히면 [릴리스 페이지](https://github.com/techkwon/leafcanvas/releases)에서
`leafcanvas-cli-<버전>-windows-x64.zip`과 `SHA256SUMS.txt`를 브라우저로 한 폴더에 받은 뒤 실행합니다.

```powershell
pwsh -NoProfile -File skills/leafcanvas/scripts/Get-LeafcanvasCli.ps1 -SourceDir <받은 폴더>
```

이미 CLI가 있다면 환경 변수 `LEAFCANVAS_CLI`에 실행 파일 경로를 넣거나 `PATH`에 두면 그것을 씁니다
(스킬이 맞춘 버전과 정확히 같을 때만).

내려받은 zip은 스크립트에 고정한 버전별 SHA-256과 대조합니다. 고정값이 없는 새 버전은 릴리스의
`SHA256SUMS.txt`와만 대조하므로, 전송 오류는 잡지만 릴리스 자체가 바뀐 경우까지 막지는 못합니다.
CLI 실행 파일은 코드 서명이 없습니다.

## 에이전트별 참고

- **Antigravity 비대화 실행**(`agy -p`)은 터미널 명령 허락을 물을 수 없어 거부됩니다. 대화형으로 쓰거나,
  허용 규칙을 좁게 줍니다. 예: `agy -p "..." --settings '{"permissions":{"allow":["command(pwsh)"]}}'`
  (이때 에이전트에게 모든 명령을 `pwsh -NoProfile -Command "..."` 형태로 실행하라고 알려 줍니다.)
- **Codex**의 작업 폴더 쓰기 샌드박스에서 CLI가 이미 준비돼 있으면 그대로 동작합니다(편집본은 작업 폴더 안에
  저장). 처음 내려받을 때는 설치 폴더(기본 `%LOCALAPPDATA%\leafcanvas\cli`)에 써야 하므로, 막히면 한 번 직접
  `Get-LeafcanvasCli.ps1`을 실행해 두거나 `-InstallRoot`를 작업 폴더 안으로 줍니다(내려받기·압축 풀기도 그 안에서 합니다).

## 안전

- 스킬은 원본을 덮어쓰지 않도록, 매번 없는 새 경로를 골라 저장하고 `verify`로 검증하라고 지시합니다.
  다만 CLI 자체는 `-o`에 이미 있는 파일을 주면 덮어쓰므로, 에이전트가 지시를 따르는지가 마지막 방어선입니다.
- 편집본이 Apple Numbers에서 그대로 열리는지는 CLI가 확인하지 못합니다. 직접 열어 확인하세요.
- 학생 개인정보가 든 문서의 글을 외부 서비스로 보내지 말라는 지침이 들어 있습니다.

Apple, Numbers, Pages, Keynote는 미국 및 기타 국가에서 등록된 Apple Inc.의 상표입니다.
leafcanvas는 독립적으로 개발되었으며 Apple Inc.와 제휴 관계가 없고, Apple Inc.의 후원이나 승인을 받지 않았습니다.
