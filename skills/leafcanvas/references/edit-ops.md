# 편집 연산 파일 형식

`leafcanvas edit --ops <파일>`과 `verify --expect <파일>`은 같은 파일을 쓴다.
파일은 **연산 객체의 JSON 배열**이다. 각 객체의 `op`가 종류를 정하고, 정해진 키 말고 다른 키가 있으면 거부된다.
배열 순서대로 적용되며, 하나라도 거부되면 아무것도 저장하지 않는다.

```json
[
  {"op": "SetText", "id": 101, "text": "새 글"},
  {"op": "Move", "id": 102, "dx": 20, "dy": 0}
]
```

좌표·크기 단위는 포인트(pt)다. 화면 오른쪽·아래가 양수다.

## 연산 목록

| `op` | 키 | 설명 |
|---|---|---|
| `Move` | `id`, `dx`, `dy` | 객체를 상대 위치만큼 옮긴다 |
| `Resize` | `id`, `w`, `h` | 객체의 너비·높이를 정한다(그룹은 `no-evidence`) |
| `SetLocked` | `id`, `locked`(true/false) | 잠금을 걸거나 푼다 |
| `SetText` | `id`, `text`, `collapse_runs`(선택, 기본 false) | 글상자·도형의 글 전체를 바꾼다. 줄바꿈은 `\n` |
| `SetCell` | `table`, `row`, `col`, `value`(문자열) | 표 칸의 글을 바꾼다. `row`·`col`은 0부터 |
| `SetCellControl` | `table`, `row`, `col`, `value` | 체크박스는 `true`/`false`, 별점은 0~5 정수, 팝업은 선택지 번호(0부터) |
| `Delete` | `id` | 객체를 지운다(잠긴 객체는 먼저 `SetLocked false`) |
| `AddTextBox` | `sheet`, `x`, `y`, `w`, `h`, `text` | 글상자를 더한다. `sheet`는 `info`의 시트 `객체ID` |
| `AddImage` | `sheet`, `x`, `y`, `w`, `h`, `source` | 그림을 더한다. `source`는 PNG·JPEG 파일의 경로 문자열 |

- `id`·`table`은 `info`의 `그리기목록`이나 `text`의 `객체ID`에 나온 숫자다.
- `text` 출력의 `행번호`·`열번호`는 1부터이므로 `row`·`col`에는 1을 뺀 값을 쓴다.
- `AddTextBox`·`AddImage`는 문서 안에 본뜰 같은 종류의 객체가 있어야 한다. 없으면 `no-safe-exemplar`로 거부된다.
- `AddImage`의 그림은 16MiB 이하 PNG·JPEG만 받는다.
- 연산은 한 파일에 최대 100,000개, 파일 크기는 16MiB까지다.

## 예

표 객체 101의 2행 1열(텍스트 출력 기준 `행번호` 2, `열번호` 1) 글 바꾸기와 체크박스 켜기:

```json
[
  {"op": "SetCell", "table": 101, "row": 1, "col": 0, "value": "바꾼 글"},
  {"op": "SetCellControl", "table": 101, "row": 2, "col": 1, "value": true}
]
```

잠긴 글상자 고치고 다시 잠그기:

```json
[
  {"op": "SetLocked", "id": 205, "locked": false},
  {"op": "SetText", "id": 205, "text": "이름: ________"},
  {"op": "SetLocked", "id": 205, "locked": true}
]
```

시트 20에 글상자 더하기:

```json
[
  {"op": "AddTextBox", "sheet": 20, "x": 40, "y": 40, "w": 200, "h": 40, "text": "오늘의 목표"}
]
```

## 파일 저장 주의

- UTF-8로 저장한다. PowerShell 7에서는 `Set-Content -Encoding utf8NoBOM`,
  Windows PowerShell 5.1에서는 `[IO.File]::WriteAllText($path, $json, [Text.UTF8Encoding]::new($false))`.
- 오류 메시지는 내용 보호를 위해 어느 줄이 틀렸는지 알려 주지 않는다. 사용법 오류(종료 코드 2,
  `invalid-ops`)가 나면 키 이름·대소문자·숫자 형식을 다시 확인한다.
