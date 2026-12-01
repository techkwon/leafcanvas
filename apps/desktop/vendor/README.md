# 데스크톱 의존성 대체 기록

2026-11-25 사용자가 여섯 라이선스 예외 승인을 철회했다. 허용 목록 밖 코드를
Windows 제품에 넣지 않기 위해 아래 대체를 적용한다. 자체 코드는 MIT 또는 Apache-2.0이다.

- `option-ext` 0.2.0: 원본 소스를 열거나 복사하지 않았다. MIT/Apache `dirs-sys`
  0.5.0의 `src/xdg_user_dirs.rs` 호출 `user_dir.contains(&key)`만 관찰하고
  `Option<T: PartialEq>`의 값 비교 API를 독립 구현했다. `publish = false`.
- `tauri-utils` 2.9.2: 공식 Cargo 캐시의 MIT/Apache 원본을 복사했다.
  `LICENSE_APACHE-2.0`, `LICENSE_MIT`와 원본 파일의 고지는 유지한다.
  원본 출처: https://crates.io/crates/tauri-utils/2.9.2
  HTML 모듈의 dom_query 및 구형 kuchiki 연결을 제거했다. MPL 소스는 사용하지
  않았다. 허용된 html5ever 0.38의 HTML5 파서/직렬화와 자체 `html_dom.rs`를
  연결해 CSP 메타, nonce, script/style, 해시용 텍스트 선택을 구현했다.
  기존 html2 테스트를 유지하고 실제 UI index.html 및 보안 회귀 사례를 추가했다.
  구형 html feature도 같은 연결부를 사용한다. 예전 비공개 DOM API 전체를
  구현하는 라이브러리가 아니며, 핀된 Tauri 호출부에서 쓰는 API만 제공한다.
  isolation 구현도 유지하지만 제품은 Brownfield라 isolation feature는 도달하지 않는다.
  `Cargo.toml`을 변경했고, 낡은 원본 manifest/lock/캐시 표시는 제외했다.
- target-lexicon 0.12.16: Windows x64 그래프에 없다. 배포 빌드에 포함되지 않는
  Linux GTK 경로다. 라이선스 예외가 아니며 deny 대상을 실제 제품 플랫폼으로 고정한다.

`src-tauri/Cargo.toml`의 patch가 두 경로를 연결한다. 자체 option-ext는 원본과
이름/버전이 같으므로 트리에서 이 이름을 없앨 수는 없다. registry 출처가 아닌
이 폴더 경로로 연결되고 원본 MPL 구현이 없는지를 확인한다.

검증: 셸 `cargo test --test html`은 같은 잠금 그래프 안에서 실제 vendored 모듈의
기존/새 테스트를 실행한다. option-ext 단위 테스트는 자체 manifest로 실행한다.
고지는 Windows 잠금 그래프에서 도달 가능한 registry 패키지와 수정 tauri-utils의
원본 라이선스를 포함하며, 자체 코드에 사용 권한을 부여하지 않는다.
