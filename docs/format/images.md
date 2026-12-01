# 이미지와 미디어 읽기

Phase 5는 `image.toml`과 `E-0006`에 근거한 읽기 전용 모델이다. 데이터 식별자를 패키지 메타데이터의 파일 이름으로 바꾸고 `Data/` 접두사를 붙여 컨테이너의 NFC 색인으로 찾는다. 원래 이름·바이트는 바꾸지 않는다. 정규화한 이름이 중복되면 임의로 선택하지 않는다. 이름의 확장자는 로컬 기대 개수 비교에만 쓰고 형식은 매직 바이트로 판정한다.

`Document.media`는 데이터 ID와 항목 번호·종류를 연결한다. `Document.images`는 이미지·재생 객체 ID를 원본, 포스터, 마스크, 웹 URL과 연결한다. 이미지의 12번 축소 참조를 메타데이터로 해석해 원본의 `reduced` 항목 번호로 노출한다. 별도의 패키지 데이터 기록에서 축소본 관계를 추정하지 않는다. HEIF에서 연결 수는 출력만 하며 고정 기대값으로 단언하지 않는다.

| 매직 판정 | 모델·SVG 동작 |
|---|---|
| PNG·JPEG·GIF | `image href="lcmedia:N"`, 디코딩 없이 원본 참조 |
| PDF | `render-in-ui`, 항목 참조와 한국어 자리 표시. PDF 렌더링은 후속 UI 단계 |
| TIFF·HEIF·실제 JP2 | `Unsupported(decoder-needed)`, 디코딩 없이 자리 표시 |
| 동영상·소리 | `playable-in-ui`, 가능한 포스터 표시·원본 항목 참조 |
| 웹 비디오 | 포스터·이스케이프한 URL 메타데이터·한국어 배지. URL을 요청하는 요소를 만들지 않음 |
| 모르는 매직 | 원본 보존, 자리 표시와 `decoder-needed` 목록 |

웹 URL과 내부 파일 이름은 `info`나 로컬 실행기 출력에 들어가지 않는다. 문자열은 SVG 속성에 넣기 전에 XML 이스케이프하며 XML 1.0에서 금지된 문자는 대체 문자로 바꾼다. 웹 URL은 비활성 `data-lc-url` 문자열이다. 앱에서 여는 동작은 후속 UI 범위다.

마스크는 참조 대상의 자체 배치와 Phase 4 경로를 사용한다. 자연 크기와 마스크 배치 크기의 비율 및 위치·회전·뒤집기를 `clipPath`에 적용한다. 지원하지 않는 마스크는 원본 이미지를 잘리지 않은 채 그리지 않고 해당 객체를 해석 오류 목록과 자리 표시로 남긴다. 실제 앱과의 픽셀 수준 비교는 아직 하지 않았다.

## 내보내기

- `none`: `lcmedia:N` 참조를 유지하고 미디어를 추출하거나 전체로 읽지 않는다.
- `link`: 선택한 시트가 참조하는 미디어만 `media/entry-00000000.<매직 확장자>`처럼 안전한 숫자 이름으로 저장한다. SVG에는 상대 참조를 쓴다.
- `embed`: 참조한 원본 바이트를 MIME·base64 데이터 URI로 넣는다. 코덱 변환은 하지 않는다.

내부 경로를 출력 파일 이름으로 쓰지 않으며 기존 파일은 덮어쓰지 않는다. 실패하면 이번 실행이 만든 파일·폴더만 정리한다. 기존 컨테이너 제한에 따라 한 항목은 16MiB, 미디어 합계와 결과 SVG는 64MiB 이내다. 초과 시 오류를 반환한다. 합성 검사에서만 link/embed를 사용한다. 샘플 입력의 link/embed와 보호된 폴더로의 출력은 거절한다.

## 검사

```powershell
$env:CARGO_BUILD_JOBS = 4
$env:RUSTUP_TOOLCHAIN = 'stable'
cargo run -p xtask -- fixtures --check
cargo test -p lc-model --test media
cargo test -p lc-render
cargo test -p lc-cli
cargo build --release -p lc-cli
pwsh -NoProfile -File tests/Phase5.ps1
$env:LEAFCANVAS_SAMPLES = "$PWD/samples"
cargo run --release -p xtask -- local-samples
```

실제 샘플에서는 가림 로컬 실행기만 사용한다. 파일별 기대값은 `tests/local/expected.toml`의 숫자이며 확장자별 참조와 매직별 참조·항목 개수를 분리해 출력한다. L0·와이어 왕복·기존 기하·획 검사를 유지한다. 합성 fixture는 직접 만든 바이트이며 실제 앱 호환 파일이라는 주장은 하지 않는다.

갤러리는 이미지 객체의 별도 읽기 뷰다. `Image.gallery.images`는 기록 순서의 원본 참조와 명시적 축소본을 유지한다. 현재 선택 메타데이터를 바꾸지 않고 첫 이미지를 `source`로 표시하며 SVG에 `data-lc-gallery-count`와 한국어 장수 안내를 남긴다. 나머지 이미지는 내보내기를 위해 읽거나 추출하지 않는다. 비어 있거나 잘못된 참조는 객체별 `media-parse-error`로 남긴다. 근거는 [E-0009](evidence/E-0009.md), 합성 값 일치와 로컬 두 갤러리의 개수·참조 연결 검사다.
