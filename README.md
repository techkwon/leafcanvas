# leafcanvas

**leafcanvas**는 학습지를 기기 안에서 열고 편집하는 독립 오픈소스 교육용 도구입니다. Apple의 Numbers에서 쓰는 `.numbers` 파일을 열고, 지원하는 항목을 편집해 `.numbers` 형식으로 저장할 수 있습니다. Pages의 `.pages` 파일과 Keynote의 `.key` 파일은 보기만 지원합니다. 파일은 사용자의 기기에서만 처리합니다.

웹에서 바로 쓰기: https://techkwon.github.io/leafcanvas/ · [개인정보 처리방침](https://techkwon.github.io/leafcanvas/privacy.html)

- 비공식·독립 구현입니다. 형식 호환이 완전하지 않을 수 있으니 **편집하기 전에 원본 파일을 따로 보관**해 주세요. 소프트웨어는 라이선스 조건에 따라 보증 없이 있는 그대로 제공합니다.
- Apple, Numbers, Pages, Keynote, iCloud는 미국 및 기타 국가에서 등록된 Apple Inc.의 상표입니다. leafcanvas는 독립적으로 개발되었으며 Apple Inc.와 제휴 관계가 없고, Apple Inc.의 후원이나 승인을 받지 않았습니다.

최신 형식과 구형 XML 형식의 `.numbers` 문서를 지원합니다. zip으로 한 번 더 묶여 내려온 문서도 그대로 엽니다. 지원하는 객체는 이동·크기 조절·텍스트·표 셀 수정이 가능하며, 문서에 따라 글상자와 그림을 추가할 수 있습니다. 편집본이 원래 앱에서 그대로 열리는지는 [수동 확인 점검표](docs/verification/manual-open-checklist.md)로 확인합니다.

## CLI

Windows용 실행 파일은 [릴리스](https://github.com/techkwon/leafcanvas/releases)에서 내려받을 수 있습니다(`leafcanvas-cli-<버전>-windows-x64.zip`, 설치 필요 없음).

직접 빌드하려면 PowerShell에서 저장소 루트를 열고 실행합니다. 예시는 합성 학습지를 사용합니다.

```powershell
$env:CARGO_BUILD_JOBS = 4
cargo build --release -p lc-cli
.\target\release\leafcanvas.exe --help
.\target\release\leafcanvas.exe help edit
.\target\release\leafcanvas.exe info fixtures/synthetic/text.numbers --json
.\target\release\leafcanvas.exe export fixtures/synthetic/text.numbers --sheet all --format svg -o target/example-svg
.\target\release\leafcanvas.exe edit fixtures/synthetic/text.numbers -o target/example-edited.numbers --set-text 101 '편집 예시'
.\target\release\leafcanvas.exe verify fixtures/synthetic/text.numbers target/example-edited.numbers --json
```

`info`는 문서 정보를 가려서 보여 줍니다. `edit`은 편집본을 새 파일로 저장하고, `verify`는 원본과 저장본을 대조합니다. 편집 연산 파일이 있다면 `verify`에 `--expect <연산.json>`을 붙여 해당 변경도 검사할 수 있습니다. [저장 안전성](docs/format/write-safety.md)

## AI 에이전트 스킬

[`skills/leafcanvas`](skills/leafcanvas/SKILL.md)는 이 CLI를 쓰는 에이전트 스킬입니다. Claude Code, OpenAI Codex,
Google Antigravity에서 같은 파일을 그대로 씁니다. 학습지 글 보기·표 칸 고치기·SVG 내보내기를 대화로 맡기면
원본은 그대로 두고 새 파일로 저장한 뒤 검증합니다. 설치는 `pwsh -NoProfile -File skills/install.ps1`,
자세한 내용은 [skills/README.md](skills/README.md)를 보세요(Windows 전용).

## 웹과 Windows

- 웹에서 파일을 놓거나 열어 문서를 편집하고, 편집본을 내려받거나 PDF로 내보낼 수 있습니다. [웹 빌드와 실행](apps/ui/README.md)
- Windows 앱은 파일 선택 창, 네이티브 저장과 PDF 내보내기를 제공합니다. [Windows 빌드와 설치](apps/desktop/README.md)

## 개발과 검증

PowerShell 7과 Rust stable(MSVC, rustfmt·clippy 포함)이 필요합니다.

```powershell
$env:CARGO_BUILD_JOBS = 4
cargo build --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check licenses
pwsh -NoProfile -File scripts/Check-Hygiene.ps1
pwsh -NoProfile -File scripts/Inspect-Package.ps1
```

`cargo-deny`가 없으면 `cargo install cargo-deny --locked`로 설치합니다. 쓰기 범위가 제한된 환경에서는 `--root target/tools`로 설치한 뒤 해당 `bin`을 현재 세션의 `PATH`에 추가합니다. rustup 갱신 권한이 없고 stable이 이미 설치되어 있다면 `$env:RUSTUP_TOOLCHAIN = 'stable'`로 설치된 도구를 선택합니다.

## 구조

- `crates/lc-container/`: 범위 기반 ZIP/ZIP64·IWA 읽기, 변경 항목 저장 계획과 원자적 저장입니다.
- `crates/lc-wire/`, `lc-schema/`, `lc-model/`, `lc-render/`: 무손실 와이어·근거 필드 표·문서 해석·SVG 렌더링입니다.
- `crates/lc-edit/`: 기존 객체 편집, 거부 검사, 변경 추적과 L0–L3 검증입니다.
- `crates/lc-cli/`: 실행 파일 `leafcanvas`의 명령 인터페이스입니다.
- `xtask/`: 합성 fixture 생성·검사, 가림 로컬 샘플 왕복 검사, 수동 확인 묶음 생성입니다.
- `scripts/Inspect-Package.ps1`: UTF-8 항목 이름으로 형식을 구분하고 파일별 오류가 있어도 계속합니다. 본문이나 내부 항목 이름은 출력하지 않습니다. 렌더링 호환성을 검증하지 않습니다.
- `scripts/Check-Hygiene.ps1`: 금지된 추적 파일과 제품 이름을 검사합니다.

`samples/`는 로컬 전용이며 Git과 CI에서 제외합니다. 샘플 본문·이미지·미리보기를 외부 서비스에 보내거나 제품에 포함하지 않습니다. CI에서는 자체 작성 합성 fixture만 사용합니다.

UI 문구는 한국어만 사용합니다. HEIF·JP2는 v1에서 자리 표시만 하며, 기존 펜 획 렌더링은 v1, 새 획 생성은 v1.1 범위입니다. 연구 도구는 로컬 교차 확인에만 사용합니다.

Copyright (c) 2026 techkwon. MIT 또는 Apache-2.0 라이선스로 배포합니다(`LICENSE-MIT`, `LICENSE-APACHE`).
