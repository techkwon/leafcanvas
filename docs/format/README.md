# 형식 지식과 근거

형식 사실은 `spec/fields/*.toml`에 자체 이름으로 최소한만 기록한다. 외부 생성 스키마·형식 ID 이름 표를 열어 옮기거나 배포하지 않는다. 보관한 샘플의 본문·내부 이름·이미지·바이트도 기록하지 않는다.

각 필드는 `number`, `wire`, `kind`, `repeated`, `name`, 한국어 `doc`, 비어 있지 않은 `evidence` 배열을 가진다. `lc-schema/build.rs`는 일곱 표(package/document/drawable/shape/image/text/table)를 검증해 필드 상수·접근 함수를 생성한다. 와이어/해석 불일치·중복 필드·근거 누락·잘못된 근거 ID·근거 파일 누락/빈 파일은 빌드 오류다. 기존 container 표는 프레이밍 전용 생성기를 유지한다.

근거 파일은 `evidence/E-NNNN.md`다. 날짜, 주장, 방법, 관찰 대상, 수치, 고정 테스트 이름을 적는다. 방법은 차이쌍 관찰·합성 값 일치·실제 파일별 개수 일치 중 하나 이상이다. 샘플은 SHA-256 앞 12자리로만 부르고 개수·숫자 경로만 기록한다. 합성 자료만으로 실제 호환성을 입증했다고 주장하지 않는다.

발견에는 `leafcanvas dump <경로> --references`를 쓴다. 문자열 대신 숫자 형식 ID·필드 번호 경로·대상 형식 ID·개수만 출력한다. 길이 필드를 최대 깊이 4로 탐색하는 **후보 탐색**이다. 임의 숫자가 우연히 객체 ID와 같을 수 있으므로 그 결과만으로 필드 의미를 확정하지 않는다. 문서 순서와 파일별 독립 기대 개수로 대조한다.

선택적 연구용 교차 확인은 `LEAFCANVAS_CROSSCHECK_PYTHON`에 기존 로컬 numbers-parser 인터프리터를 지정하고 `cargo run --release -p xtask -- local-samples`를 실행한다. `tools/research/crosscheck_skeleton.py`는 공개 API로 시트·표 개수만 반환하며 모든 라이브러리 출력과 오류 본문을 차단한다. 생성 스키마나 ID 이름 표를 읽지 않는다. 근거에는 실행 여부만 기록한다. 제품 의존성·CI에는 포함하지 않는다.

현재 모델은 문서→시트→최상위 객체와 그룹 자식 순서를 보존한다. 전체 물리 객체 표에서 인식한 도형·이미지·그룹·표·차트·동영상/소리를 한 번씩 센다. 최상위 목록에 없는 객체도 따로 보존하며 가짜 시트에 붙이지 않는다. 도형 분류는 글상자와 기존 획을 포괄하며 Phase 4 기하·Phase 5 미디어·Phase 6 글 읽기 뷰를 함께 제공한다. 차트·동영상/소리·모르는 목록 객체와 해석 오류는 미지원 목록에 둔다. 위치가 확인된 객체에는 경계를 제공한다.

지원하지 않는 메타데이터 형식은 전부 숫자 ID와 개수로 보고한다. 이는 알 수 없는 그리기 객체와 구분한다. 원본 Graph·와이어·패키지는 바꾸지 않으며 병합 객체는 계속 편집 불가다.

모델의 총 참조 수와 순회 단계는 각각 131,072개, 읽은 IWA 스트림 합계는 64MiB로 제한한다. 반복 시트 참조나 순환 그룹이 무제한 확장되지 않는다. 그룹 해석 실패는 해당 객체를 편집 불가로 만든다. 병합 객체는 기준 본문만 읽기 뷰에 사용하고 패치 의미 적용은 후속 단계로 남긴다.

글 저장소·속성 표·편집 등급·폰트 대체·샘플 출력 차단은 [글 읽기](text.md)와 [E-0007](evidence/E-0007.md)을 따른다.


표의 셀 저장소·문자열 참조·병합·크기·컨트롤 도메인은 [표 읽기](table.md)와 [E-0008](evidence/E-0008.md)을 따른다. 갤러리 순서와 첫 장 표시는 [E-0009](evidence/E-0009.md)에 기록한다. 어느 읽기 뷰도 원본 Graph나 저장 바이트를 바꾸지 않는다.

기존 객체의 편집·필드별 변경 추적·ZIP/IWA 저장·L0–L3 검증은 [저장 안전성](write-safety.md)과 [E-0010](evidence/E-0010.md)을 따른다. L4는 [실제 앱 수동 확인](../verification/manual-open-checklist.md)으로 별도 판정한다.

## 문서·발표 읽기 전용 추정 보기 (Phase 12)

`kind.rs`는 `Spreadsheet`, `WordProcessing`, `Presentation`, `Unknown`을 사용한다.
확장자는 읽기 전용 종류의 힌트이며, 알려진 문서 루트와 스프레드시트 참조 구조도
함께 검사한다. 발표 루트가 같은 형식 번호를 쓰므로 번호 하나만으로 편집을 허용하지
않는다. 파일 확장자를 바꿔도 모르는 루트의 문서는 편집 가능해지지 않는다.

`canvas_guess.rs`는 알려진 공통 객체를 가리키는 상위 객체별로 캔버스를 만들고
루트 참조 순서를 우선하고 미확인 부모는 물리 기록 순서로 잇는다. 기존 그룹 자식은 부모와 함께 그린다.
참조 봉투는 보수적으로 검사하며 중첩 깊이·순회 예산을 둔다. 패키지의 알려진
미리보기 이미지 참조가 있으면 첫 캔버스로 제공한다. `info`와 SVG 메타데이터의
`추정 보기` 표시는 정밀 조판이나 실제 슬라이드 수를 보장하지 않는다는 뜻이다.

실제 로컬 공개 테스트 데이터의 숫자 참조는 [E-0017](evidence/E-0017.md)과
`spec/fields/document.toml`에 기록했다. 정확한 쪽 나눔·마스터·테마·애니메이션은
해석하지 않는다. 별도 중첩 묶음·독립 gzip XML과 문서·발표 구형 XML 변형은
안내 후 종료3을 허용한다. 읽기 전용 편집은 `kind-read-only`(종료5), 무변경 저장은
원본 전체 복사로 L0를 유지한다. 실제 파일은 로컬 실행기에서만 사용하고 저장소에는
독자 작성한 추정 알고리즘 fixture만 넣는다.

## Pages·Keynote 편집 확장 (2026-11-27)

두 형식의 열기·편집·저장과 원래 앱에서의 재열기를 검증한다. 기능을 CLI에서 먼저 구현하고, 웹과 Windows 연결을 검증한 뒤 성능을 확인한다.

LibreOffice의 파일 형식 안내와 Document Liberation의 시험 자료 지침을 참고해 앱과 문서 세대별로 검증 범위를 나눈다. 가져오기, 표시, 편집본 검증은 각각 결과를 기록한다. [LibreOffice 변환 필터](https://help.libreoffice.org/latest/en-US/text/shared/guide/convertfilters.html) · [Document Liberation 기여 안내](https://www.documentliberation.org/contribute/)

numbers-parser의 공개 API는 셀의 값·자료형과 표시 문자열을 구분한다. 표 회귀에서도 같은 관점을 사용하고 자체 합성 파일과 관측 근거로 구현을 검증한다. [numbers-parser 셀 데이터](https://masaccio.github.io/numbers-parser/quick-start.html#cell-data)

2026-11-27의 가림 검사에서 16개 중 직접 IWA 6개가 추정 SVG 41개를 생성했다. 나머지 10개는 미지원 변형이며 16개 모두 무변경 복사 L0를 통과했다. `local-samples --other-kinds`는 파일 이름 대신 SHA-256 앞 12자리와 검사에 필요한 개수만 보고한다.

- **Pages**의 본문 저장소는 루트와 흐름의 같은 저장소 참조를 대조한다. 본문 소유 관계, 쪽 나눔과 구역 배치, 글과 별도로 배치된 객체의 편집 규칙을 확인한다.
- **Keynote**는 주 슬라이드 목록을 명시된 참조 경로로 순회하고 슬라이드 순서와 객체 소유 관계를 확인한다. 마스터·테마·별도 목록의 객체는 판정 근거가 있는 경로에서 해석한다.
- 기존 객체의 글과 기하, 표·그림, 추가·삭제는 형식별 소유 관계와 저장 규칙을 검증한 뒤 제공한다. 추정 객체는 읽기 전용으로 표시한다. 쓰기는 L1–L3와 원래 앱 재열기에서 검증하고, 구형과 중첩 묶음은 각각 관측한 변형으로 관리한다.

CLI `info`는 읽기 전용 추정 보기와 함께 `본문 연결 확인` 또는 `확인된 주 슬라이드 참조 수`를 표시한다. 본문은 루트와 흐름이 같은 실제 글 저장소를 가리킬 때 표시한다. 발표는 주 목록의 순서와 빈 슬라이드 참조를 보존하며, 루트·목록·슬라이드 자체를 그리기 객체로 받아들이지 않는다. 쪽 나눔, 테마 배치, 개별 객체의 편집 가능 여부는 별도 검증이 남아 있다.

`export --primary-slides`는 확인된 Keynote 주 목록에 `--sheet 번호|all`을 적용한다. 별도로 추정한 화면은 제외하고, 미해석 객체가 있는 경우 SVG에 위치·크기 확인 안내를 표시한다. 현재 가림 검사에서 실제 Keynote 3개가 각각 주 슬라이드 SVG 1장을 생성했다.

웹과 Windows 뷰어도 주 목록이 확인된 Keynote에는 같은 SVG 표시와 `슬라이드` 탭을 사용한다. 빈 슬라이드와 순서를 유지하고, 구조가 확인되지 않은 파일에는 추정 보기를 제공한다. Pages·Keynote 수정 전후의 숫자 필드 비교는 [비교 증거 절차](../verification/manual-open-checklist.md#pageskeynote-비교-증거)를 따른다.

### CLI 저장 미리보기

`export --saved-preview`는 직접 IWA 스트림이 없는 일부 `.pages`·`.key` 압축 문서에서 겉 압축에 저장된 PNG 또는 JPEG 한 장을 읽기 전용 SVG로 내보낸다. 기본값은 그림 내장이며 `--media link`로 별도 그림 파일을 만들 수 있다.

```text
leafcanvas export archive.pages --sheet 1 --format svg --saved-preview -o preview
```

저장된 그림의 크기와 구조를 확인하고 한 장을 표시한다. 본문 구조와 전체 쪽 수는 별도 확인이 필요하다. 웹과 Windows는 같은 그림을 **저장된 미리보기 · 읽기 전용**으로 표시한다. 에고라이트와 Windows NSIS 추출본에서 합성 `.pages`·`.key` 그림 디코딩을 확인했다. 손상 파일로 교체할 때 웹의 현재 문서는 유지됐고 Windows에서 손상 파일 열기를 거부했다.

### CLI 글 편집 실험

`edit --experimental-text`는 구조가 확인된 Pages 본문이나 Keynote 주 슬라이드의 단독 글 객체를 같은 확장자의 새 사본으로 저장한다. 대상은 Pages의 문서 루트 ID 또는 Keynote의 글 도형 ID다. 한 글 저장소 안에서 문자별 UTF-8·UTF-16 길이, 줄바꿈·제어 문자 위치와 기존 서식 구간을 유지한다. `verify --experimental-text --expect`는 같은 연산을 재생해 L1–L3를 확인한다.

```text
leafcanvas edit original.pages --experimental-text --ops expected.json -o copy.pages
leafcanvas verify original.pages copy.pages --experimental-text --expect expected.json --json
```

`expected.json`은 기존 `SetText` 연산 형식을 쓴다. `local-samples --other-kinds-text`는 가림 실행기에서 임시 복사본으로 검사하고 SHA-256 앞 12자리와 판정만 출력한다.

웹과 Windows의 **글 편집 시험**은 확인된 Pages 본문이나 Keynote 글 도형에서 각 문자의 UTF-8·UTF-16 길이를 유지하는 교체를 허용한다. 기존 서식 구간과 줄바꿈을 유지하며, 편집을 반영하기 전에 사본의 L1–L3를 검증한다. 저장은 같은 확장자의 새 사본으로 한다. 에고라이트와 Windows NSIS 추출본에서 합성 문서의 실행 취소·다시 실행·저장·재열기를 확인했다. 실제 문서의 편집과 원래 Apple 앱 재열기는 별도 검증 대상이다.

### Keynote 객체 이동 실험

`edit --experimental-move`는 확인된 주 슬라이드에 단독으로 직접 배치된 도형·그림·표의 위치를 새 `.key` 사본에서 바꾼다. `verify --experimental-move --expect`로 이동 좌표와 원본 구조·다른 객체의 보존을 확인한다. `local-samples --other-kinds-move`는 같은 검증을 가림 실행기의 임시 사본에서 진행한다.

웹과 Windows에서는 확인된 `.key` 문서에서 **이동 시험 시작**을 눌러 이동이 허용된 객체를 끌 수 있다. 실행 취소와 다시 실행을 지원한다. **편집본 저장**은 웹에서 새 `.key` 사본을 다운로드하고, Windows에서 새 경로를 선택하는 저장 대화상자를 연다. 사본은 다시 열면 읽기 전용으로 시작한다. 에고라이트와 Windows 설치본에서 이 흐름과 CLI L1–L3를 합성 문서로 검증했다. 실제 Keynote에서의 사본 재열기는 별도 확인이 필요하다.

### Keynote 그림 크기 변경 실험

`--experimental-resize`는 확인된 주 슬라이드에 직접 놓인 마스크 없는 그림 한 개를 같은 비율로 크기 변경한다. 위치와 그림 데이터를 보존하며 별도 `.key` 사본으로 저장한다. `resize.json`은 `Resize` 연산 한 개를 담는다.

```text
leafcanvas edit original.key --experimental-resize --ops resize.json -o copy.key
leafcanvas verify original.key copy.key --experimental-resize --expect resize.json --json
```

웹과 Windows의 **그림 크기 시험**은 확인된 그림 하나를 선택해 **절반 크기** 또는 **두 배 크기**로 바꾸고 새 `.key` 사본을 저장한다. 합성 그림의 반복 변경, 실행 취소·다시 실행, 사본 재열기와 마스크가 있는 그림의 편집 차단을 확인했다.

### Keynote 그림 이동과 크기 변경을 한 사본에 적용

`--experimental-placement`는 확인된 같은 그림 ID의 `Move`, `Resize` 연산을 이 순서로 하나씩 받는다. 두 변경과 나머지 미디어 보존을 L1–L3로 검증한 후 새 `.key` 사본을 저장한다.

```text
leafcanvas edit original.key --experimental-placement --ops placement.json -o copy.key
leafcanvas verify original.key copy.key --experimental-placement --expect placement.json --json
```

웹과 Windows의 **그림 배치 시험**에서는 확인된 그림을 선택하고 끌어서 위치를 바꾼다. 같은 그림에 **절반 크기** 또는 **두 배 크기**를 적용할 수 있으며 각 변경을 실행 취소하거나 다시 실행할 수 있다. **편집본 저장**은 두 변경을 새 `.key` 사본에 기록한다. 사본을 열면 읽기 전용으로 시작한다. 원래 Keynote에서의 재열기는 확인이 필요하다. [검증 기록](evidence/E-0017.md)
