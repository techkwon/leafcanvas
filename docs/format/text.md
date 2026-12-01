# 글 읽기와 내보내기

`lc-model/src/{text,style}.rs`는 원본 Graph를 바꾸지 않고 `Document.texts`(저장소 ID→글·문단·런·속성 표·편집 등급), `text_owners`(그림 객체→저장소), `text_boxes`를 만든다. 근거는 [E-0007](evidence/E-0007.md)과 `spec/fields/text.toml`이다. 잘못된 UTF-8·색인·참조·서식은 `unsupported-text`로 남기며 다른 정상 저장소는 계속 읽는다.

글 조각은 원래 순서대로 합치고 줄바꿈으로 문단을 나눈다. 속성 표의 UTF-16 색인을 UTF-8 바이트 경계로 바꾸며, 이모지의 중간·범위 밖·중복·역순은 거절한다. 문단/글자 서식과 그 상위 서식에서 글꼴 이름·크기·RGB 색상·굵게·기울임·정렬을 읽는다. 상속 깊이는 64, 글 저장소는 16MiB, 읽은 IWA 전체는 기존 64MiB 제한이다. 단일 `text` 출력에서 본문 합계는 64MiB로 제한한다.

`single-run`은 단일 서식, `collapsible`은 서식 합치기가 가능한 구조, `locked-content`는 내용 편집 불가 구조다. 원본 표와 모르는 열은 Graph에 그대로 남고, 링크·끼워 넣은 객체·필드·미해석 내용·미해석 열·병합 저장소는 보수적으로 막는다. 저장소 등급은 Phase 8 검증의 입력이며 편집/쓰기 구현이나 실제 앱 호환성 보장은 아니다.

SVG에서는 원래 도형 경로 위에 `foreignObject`와 XHTML `div/p/span`을 겹친다. 기존 `data-lc-id`·그룹 변환·쌓임 순서·경계를 유지하며 저장소 ID와 등급은 `data-lc-storage`/`data-lc-editability`로 남긴다. 문단의 공백·줄바꿈을 보존하고 단순 자동 줄바꿈을 사용한다. 본문은 XML 이스케이프하고 XML 금지 문자는 U+FFFD로 표시한다. 원문은 모델·JSON에 그대로 있다. 링크는 글자만 표시하며 주소를 요청하는 요소는 만들지 않는다.

`spec/fonts.toml`은 문서 글꼴 이름을 정적 CSS 스택으로 바꾼다. 일치하지 않는 이름의 기본값은 `"Malgun Gothic", "Noto Sans KR", sans-serif`다. 빌드 생성기가 TOML·이름·중복·스택을 검증한다. 문서의 임의 글꼴 이름을 CSS에 끼워 넣지 않고 글꼴 파일을 포함하거나 내려받지 않는다.

사용자 파일에서 다음 명령을 쓸 수 있다. 시트 번호는 문서 순서의 1부터다. 표 셀의 글 추출은 Phase 7 범위다.

```powershell
$env:CARGO_BUILD_JOBS=4
cargo run -p lc-cli -- text fixtures/synthetic/text.numbers --json
cargo run -p lc-cli -- text fixtures/synthetic/text.numbers --sheet 1
pwsh -NoProfile -File tests/Phase6.ps1
```

`text`는 저장소 원문을 출력하므로 저장소의 `samples/`와 `LEAFCANVAS_SAMPLES` 아래에서는 경로 정규화 뒤 종료 2로 차단한다. 로컬 샘플에서는 이 명령을 실행하지 않는다. 대신 허용된 `xtask local-samples`가 SHA 앞 12자리·글자 수·등급 수·표 번호/행 개수·오류 개수만 출력하고 SVG는 메모리에서 검사한다. 샘플 본문·글꼴·언어·링크·SVG는 로그에 남기지 않는다.

정밀 조판(탭·목록 기호·세로쓰기·글 감싸기), 추가 속성의 세부 의미, 실제 앱의 시각 일치·저장·재열기는 아직 다루지 않는다. 해석하지 않은 원본 바이트는 보존한다.
