# SVG 내보내기와 수용 검사

`leafcanvas export <합성 파일> --sheet N|all --format svg --media none|link|embed -o <폴더>`는 시트별 SVG를 쓴다. 시트 번호는 문서 순서의 **1부터** 시작하며 객체 ID나 시트 이름을 번호로 쓰지 않는다. 출력 파일은 `sheet-0001.svg`, `sheet-0002.svg`처럼 원래 시트 번호를 유지한다. 한 시트만 내보내도 해당 번호를 유지한다.

SVG 루트는 `http://www.w3.org/2000/svg` 네임스페이스를 사용한다. `viewBox`는 유한한 숫자 네 개이며 너비와 높이는 양수다. 음수 좌표를 0으로 잘라내지 않고 내용 경계에 포함한다. 객체 래퍼는 숫자 `data-lc-id`를 가진 SVG `g` 요소다. 한 시트의 ID는 중복되지 않으며 같은 입력·옵션을 반복하면 ID와 SVG 바이트가 같다. 그룹 자식은 부모 좌표계의 변환을 누적한다. 객체 쌓임 순서는 부모의 그리기 목록 순서로 정한다.

형식에 대한 해석은 `spec/fields/*.toml`과 각 항목이 가리키는 근거 기록으로 제한한다. 아직 해석하지 않은 경로·스타일·미디어는 근거 없이 추정하지 않는다. 내보내기는 원본 패키지를 고치지 않는다. Phase 5부터 이미지·마스크·포스터와 미디어 항목 참조를 표현하며 `link`·`embed`를 지원한다. 상세한 형식별 처리와 제한은 `images.md`를 따른다.

## 합성 CLI 검사

```powershell
$env:CARGO_BUILD_JOBS = 4
cargo build --release -p lc-cli
pwsh -NoProfile -File tests/Phase4.ps1
```

기본 입력은 `fixtures/synthetic/model-skeleton.numbers`, 음수 좌표 입력은 `fixtures/synthetic/geometry.numbers`다. `-Path`, `-NegativePath`, `-Executable`로 지정할 수 있다. 두 입력 모두 저장소의 `fixtures/synthetic` 안에 있는 합성 파일이어야 한다. 스크립트는 경로의 연결·정션까지 정규화하고 `samples` 및 `LEAFCANVAS_SAMPLES` 아래의 경로를 거부한다. 샘플 내용을 열거나 내보내지 않는다.

검사는 `info --json --redact`의 시트 수와 그리기 목록을 사용한다. 세 미디어 옵션마다 모든 시트와 개별 시트를 내보내고, 각각 재실행해 파일 이름·개수·바이트 결정성·객체 ID를 확인한다. 모든 SVG를 XML 파서로 읽고 루트·네임스페이스·양수 크기의 `viewBox`·숫자이며 중복 없는 객체 래퍼 ID를 검사한다. DTD와 외부 XML 리소스는 허용하지 않는다. 음수 좌표 fixture는 음수 x·y를 가진 `viewBox`가 있어야 한다. 잘못된 시트 번호·형식·미디어 옵션 및 출력 경로 누락은 종료 코드 2이며 출력 폴더를 만들지 않아야 한다.

이 검사는 렌더러의 합성 SVG 골든 검사와 함께 사용한다. 전체 로컬 샘플의 기하·개수 수용 검사를 대신하지 않는다. OS 임시 폴더에만 내보내고 성공·실패 모두 `finally`에서 폴더를 제거한다.

## 한 시트 내보내기 시간

```powershell
pwsh -NoProfile -File scripts/Measure-Export.ps1
pwsh -NoProfile -File scripts/Measure-Export.ps1 -Sheet 1
```

기본 입력과 실행 파일은 위와 같다. `-Path`는 같은 합성 경로 제한을 따른다. `-Sheet`는 1 이상 정수다. 빌드는 측정 전에 끝내야 하며 스크립트는 이미 빌드된 release 실행 파일을 직접 실행한다.

워밍업 한 번 뒤 다섯 번을 측정해 중앙값이 **250ms 이하**인지 판정한다. 매 실행은 새 출력 폴더를 사용한다. 프로세스 시작부터 종료, 표준 출력·오류 스트림의 읽기 완료 및 CLI의 출력 파일 쓰기를 포함한다. XML 검사와 임시 폴더 삭제 시간은 측정에 넣지 않는다. 종료 코드가 0이 아니거나 시트 파일이 없거나 XML이 잘못되면 즉시 실패한다. 각 프로세스는 30초를 넘으면 종료한다. JSON 결과에는 측정 횟수·시트 번호·중앙값·예산·통과 여부만 출력한다. 예산을 넘으면 종료 코드 1이다.

측정 결과는 실행한 합성 fixture에만 해당한다. 큰 실제 문서의 성능이나 아직 구현되지 않은 미디어 렌더링 성능의 근거로 해석하지 않는다. 샘플을 이용한 별도 측정은 이 스크립트의 허용 범위가 아니다.


소속만 확인된 자유 그리기 획도 누락하지 않는다. 명시적 자식 목록 뒤의 표시용 순서로 추가하고 `data-lc-order="unresolved"`와 모델의 `unknown-z-order`로 구분한다. 이는 원래 쌓임 순서를 복원했다는 뜻이 아니다. 그룹의 원본 자식 목록은 바꾸지 않는다. 직선 획의 자연 크기 한 축이 0이면 배치 크기도 0인 경우에만 해당 축척을 1로 유지한다. 숫자는 작은 자연 좌표가 확대 전에 사라지지 않도록 왕복 가능한 문자열로 쓴다. 내용 경계는 객체 배치와 변환한 경로의 제어점 경계·선 두께를 포함하는 보수적 합집합이다.

실제 최대 파일의 CLI 성능은 허용된 로컬 실행기 안에서만 잰다. 다음 환경 변수를 설정하면 `local-samples`가 중복 제외 뒤 최대 파일의 첫 시트에 대해 준비 실행 1회·측정 5회를 수행한다. 표준 출력·오류와 SVG 내용은 외부에 내보내지 않고 숫자 시간만 출력한다. 출력은 OS 임시 폴더에서 성공·실패 모두 삭제한다. 250ms를 초과하면 실행기가 실패한다.

```powershell
$env:CARGO_BUILD_JOBS = 4
cargo build --release -p lc-cli
$env:LEAFCANVAS_SAMPLES = "$PWD/samples"
$env:LEAFCANVAS_EXPORT_CLI = "$PWD/target/release/leafcanvas.exe"
cargo run --release -p xtask -- local-samples
```
