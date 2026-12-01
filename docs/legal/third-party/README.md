# 누락된 제삼자 원문 고지

배포된 Cargo 패키지에 독립된 LICENSE 파일이 없는 경우에만 사용하는 원문이다.
`sources.json`에 패키지 버전, 패키지의 `.cargo_vcs_info.json`에 기록된 커밋,
공식 저장소의 고정 URL, 원문 SHA-256을 기록했다. Git 원격을 fetch하지 않고
공식 원문 파일만 HTTPS로 받았다. 라이선스 허용 목록이나 예외는 추가하지 않았다.

`License-Text.ps1`은 이름·버전이 정확히 같은 항목만 사용하고 SHA-256을 다시
검사한다. alloc-stdlib은 BSD-3-Clause, tauri-plugin·UNIC·webview2 계열은
선택 가능한 MIT 원문이다. 각 라이선스는 해당 구성 요소에만 적용된다.
제품과 자체 변경분은 All rights reserved이며 제품의 사용권을 부여하지 않는다.

zune-core와 zune-jpeg는 별도 원문 대신 패키지 `src/lib.rs` 첫머리의 저작권 및
MIT/Apache/Zlib 선택 선언을 검증·보존하고 Apache-2.0을 선택한다. Apache-2.0
전문은 기존 vendor tauri-utils의 원본 `LICENSE_APACHE-2.0`을 그대로 사용한다.
그 밖에 해석되지 않은 누락은 생성 실패로 끝낸다.

생성: `cargo run -p xtask -- licenses`, 최신성 검사: `licenses --check`.
Windows 설치물에는 별도의 `THIRD-PARTY-NOTICES.txt`가 포함되며 같은 원문
보완 함수를 쓴다. 루트 `THIRD_PARTY_LICENSES.md`는 Windows/UI 고지와 CLI·WASM·
코어·검증 도구의 잠금 그래프 고지를 합친 문서다.
