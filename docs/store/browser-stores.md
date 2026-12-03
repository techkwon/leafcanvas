# 브라우저 확장 스토어 등록 조사 (크롬 · 엣지 · 웨일)

조사일: 2026-12-01. 공식 문서(developer.chrome.com, learn.microsoft.com)를 직접 읽고 정리했다.
네이버 웨일은 처음 조사 도구로는 공식 페이지가 막혔고, 이어서 지휘자가 사용자의 브라우저(EGO LITE)로
웨일 개발자센터의 「배포하기」(https://developers.whale.naver.com/distribution)와
「심사 가이드」(https://developers.whale.naver.com/review_guides)를 직접 읽어 3절에 채웠다.
거기에 없는 내용(등록비, 심사 기간, manifest 조건 등)은 그대로 「확인 못 함」이다.

대상: 무료·오픈 소스 MV3 확장 `leafcanvas`. 확장 안에 WebAssembly 웹 앱을 넣고(원격 코드 없음, 오프라인 동작),
도구 모음 단추를 누르면 확장 안의 앱 페이지를 탭으로 연다. 콘텐츠 스크립트·호스트 권한·네트워크 사용·데이터 수집 없음.

## 한눈에 비교

| 항목 | Chrome 웹 스토어 | Microsoft Edge 추가 기능 (Partner Center) | 네이버 웨일 스토어 |
|---|---|---|---|
| 등록비 | 1회 **US$5** | **없음** | 공식 안내에 비용 언급 없음(네이버 아이디로 로그인 → 계정 정보 › 개발자에서 등록) |
| 한국 개인 등록 | 가능(지원 국가 목록에 South Korea 있음) | 가능(개인 계정 유형 있음) | 확인 못 함 |
| 본인 확인 | 연락 이메일 인증 필수, Google 계정 2단계 인증 필수, 거래자/비거래자 자기 신고 | Microsoft 계정(MSA) 필요, 개인 계정은 「게시자 표시 이름 사용 가능 여부」 확인 정도로 짧음 | 확인 못 함 |
| 올리는 파일 | 확장 폴더 ZIP, 최대 2GB | 확장 폴더 ZIP (크기 제한은 문서에서 못 찾음) | 확장 폴더 ZIP (크기 제한은 안내에 없음) |
| MV3 | 사실상 필수(MV2 단계 종료) | 신규는 2022-07부터 MV3만 받음 | 확인 못 함 |
| WASM(`'wasm-unsafe-eval'`) | 허용(최소 CSP에 포함) | 크롬과 같은 Chromium 규칙 — 엣지 문서에서 직접 문구는 못 찾음 | 확인 못 함 |
| 필수 아이콘 | ZIP 안 128×128 PNG | 스토어용 로고 1:1, 권장 300×300, 최소 128×128 (언어마다 필수) | 128×128 PNG (필수) |
| 스크린샷 | **최소 1장 필수**, 최대 5장, 1280×800 또는 640×400 | 선택, 최대 6장, 640×480 또는 1280×800 | **최소 1장 필수**, 최대 4장, 1280×800 JPG 또는 PNG |
| 홍보 타일 | 작은 타일 440×280(선택), 마키 1400×560(선택) | 작은 타일 440×280(선택), 큰 타일 1400×560(선택) | 안내에 없음 |
| 설명 길이 | 요약(manifest `description`) 132자 이하, 상세 설명은 문서에 한도 없음 | 상세 설명 **250~10,000자**(언어마다 필수), 짧은 설명은 manifest `description` | 상세 설명은 선택, 평문만(HTML·마크다운 안 됨), 길이 한도 안내 없음 |
| 한국어 등록 정보 | 가능(`ko` 로캘) | 가능(언어별 등록 정보 추가) | 가능(언어 선택 필수, i18n이 된 확장은 기본 언어 자동 선택) |
| 개인정보 양식 | 단일 목적, 권한 사유, 원격 코드, 데이터 사용, 인증 체크, 개인정보처리방침 URL | 크롬과 거의 같은 5개 절(단일 목적·권한 사유·원격 코드·데이터 사용·개인정보처리방침) | 등록 화면의 별도 양식은 안내에 없음. 심사 가이드 6절(개인정보 수집 시 명시적 동의, 최소 데이터)을 지킬 것. 성인용 콘텐츠 체크 항목 있음 |
| 심사 기간 | 대부분 「며칠」, 길면 「몇 주」. 3주 넘으면 문의 | 최대 **영업일 7일** | 안내에 기간 없음 (오래된 개인 블로그에 「몇 시간」 사례) |
| 확장 ID | 첫 업로드 때 스토어가 정함, manifest `key`로 개발 중에도 같은 ID 사용 가능 | 엣지가 따로 정함(크롬 ID와 다름 — 아래 설명) | 확인 못 함 |
| 업데이트 | 새 ZIP(버전 올림) 업로드 → 심사 → 게시 | 새 ZIP(버전 올림) 업로드 → Publish → 심사(최대 영업일 7일) | 확인 못 함 |

---

## 1. Chrome 웹 스토어

### a) 개발자 계정 등록
- 곳: Chrome 개발자 대시보드. 등록 안내 https://developer.chrome.com/docs/webstore/register
- 비용: **1회 등록비.** 등록 안내 페이지 본문에는 금액이 없고, 2026-04-28 공식 블로그에
  「$5 registration fee」라고 적혀 있다. https://developer.chrome.com/blog/cws-role-expansion-developer-dashboard
  개발자 계약서는 금액을 Google이 정한다고 적는다. 결제 화면에서 금액을 다시 확인할 것.
- 한국: 등록 가능 국가 목록에 「South Korea」가 있다(위 등록 안내 페이지).
- 필수 확인
  - **연락 이메일 인증 필수**(새 계정). https://developer.chrome.com/docs/webstore/set-up-account/
  - **Google 계정 2단계 인증 필수** — 켜지 않으면 게시·업데이트가 안 된다.
    https://developer.chrome.com/docs/webstore/program-policies/two-step-verification
  - **거래자/비거래자(Trader/Non-Trader) 자기 신고**(EU 법에 따른 것). 무료 개인 프로젝트는 보통 비거래자로 신고하지만,
    판단은 개발자 책임이라고 적혀 있다. 거래자로 신고하면 법적 이름·전화(SMS 인증)·주소 등이 목록에 공개된다.
    https://developer.chrome.com/docs/webstore/program-policies/trader-disclosure
  - 실제 주소는 유료 기능·구독이 있을 때만 필요(무료라 해당 없음).
  - 게시자 이름은 목록의 「Offered by」에 보인다. 공식 사이트 URL 표시는 Google Search Console로 사이트 소유를 확인한 「인증된 게시자」만 가능(선택).
- 개발자 이메일은 계정 만든 뒤 바꿀 수 없다(등록 안내 페이지).
- 확인 시간: 등록 자체의 대기 시간은 문서에 없음. 새 게시자는 처음에 확장 2개까지만 게시 가능.

### b) 올리는 파일과 manifest
- 확장 폴더 전체를 **ZIP**으로 올린다. 2GB 넘으면 거부. https://developer.chrome.com/docs/webstore/publish
- manifest `description`은 **132자 이하.** https://developer.chrome.com/docs/extensions/reference/manifest/description
- WebAssembly: MV3의 `extension_pages` 최소 CSP가 `script-src 'self' 'wasm-unsafe-eval'; object-src 'self';`이므로 **허용.**
  다만 기본값(CSP를 안 적었을 때)은 WASM을 막으므로 manifest에 직접 적어야 한다. `'unsafe-eval'`은 설치 오류.
  https://developer.chrome.com/docs/extensions/reference/manifest/content-security-policy
- 개인정보 탭의 원격 코드 질문에는 「No, I am not using remote code」를 고른다(MV3는 원격 코드 금지).

### c) 등록 정보 그림·글
https://developer.chrome.com/docs/webstore/images , https://developer.chrome.com/docs/webstore/cws-dashboard-listing
- 아이콘(필수): ZIP 안 **128×128 PNG**, 그림은 96×96에 사방 16px 투명 여백 권장.
- 스크린샷(**최소 1장 필수**): 최대 5장, **1280×800**(권장) 또는 640×400, 모서리 각지게, 여백 없이.
- 작은 홍보 타일 440×280: **선택**(없으면 목록에서 뒤로 밀림). 마키 1400×560: 선택(없으면 마키 추천 불가).
- 상세 설명: 길이 한도는 문서에 없음. 첫 문장에 기능을 짧게 쓰라고 권장. 빈 설명·아이콘·스크린샷 없음은 거부 사유.
- 언어: 등록 정보 언어를 정하고 `_locales`별로 설명·스크린샷을 현지화할 수 있다. `ko`(한국어) 지원.
  https://developer.chrome.com/docs/extensions/reference/api/i18n
- 홈페이지 URL·지원 URL은 선택.

### d) 개인정보
https://developer.chrome.com/docs/webstore/cws-dashboard-privacy
- 개인정보 관행 탭: ① 단일 목적 설명 ② manifest 권한별 사유 ③ 원격 코드 여부 ④ 수집하는 데이터 종류 체크 ⑤ 제한적 사용 준수 인증 체크 ⑥ 개인정보처리방침 URL.
- 정책상 개인정보처리방침은 사용자 데이터를 다루는 확장에 필수(「you must post an accurate and up to date privacy policy」, Program Policies › Privacy Policy).
  데이터를 전혀 안 다루면 필수 조건 문구는 확인하지 못했다. 이미 URL이 있으니 넣는 것이 안전하다.
- 권한이 없으면 권한 사유 칸도 거의 없다(`storage` 등을 넣으면 그 사유를 써야 함).

### e) 심사
https://developer.chrome.com/docs/webstore/review-process
- 대부분 「a few days」, 길면 「up to a few weeks」. 3주 넘게 대기면 지원팀 문의.
- 더 오래 걸리는 경우: 새 개발자·새 확장, 위험 권한, 큰 코드, 읽기 어려운 코드(난독화 금지, 압축 코드는 늦어질 수 있음), 이전 거부 뒤 재제출.
  → WASM 바이너리와 번들된 JS가 크면 심사가 길어질 수 있다. 소스가 공개 저장소에 있으면 심사 메모에 링크를 남기는 것이 좋다(문서에 「test instructions」 칸 있음).
- 관련 정책(https://developer.chrome.com/docs/webstore/program-policies/policies)
  - 키워드 남용: 「irrelevant or excessive metadata」 금지. 같은 키워드를 5번 넘게 반복하거나 브랜드 목록을 나열하면 위반
    (https://developer.chrome.com/docs/webstore/program-policies/listing-requirements).
  - 사칭·상표: 「Don't pretend to be someone else」, 「Don't infringe on the intellectual property rights of others」
    (Impersonation & Intellectual Property). → 이름에 다른 회사 제품명을 넣지 말고, 설명에서 파일 확장자를 밝히고 「관련 없음」 고지를 다는 방식이 맞다.
  - 오해 소지: 「Descriptions of your product must directly state the functionality」.
  - 최소 기능: 「Extensions must provide a basic degree of functionality and utility」. 다른 사이트로 보내기만 하는 확장은 안 된다 → 확장 안에 앱이 다 들어 있으므로 해당 없음.
  - 단일 목적: 「a single purpose that is narrow and easy to understand」.

### g) ID와 업데이트
- 확장 ID는 대시보드에 처음 올릴 때 정해진다(「Item ID」). 대시보드의 공개 키를 manifest `key`에 넣으면 개발 중에도 같은 ID가 된다.
  https://developer.chrome.com/docs/extensions/reference/manifest/key
- 업데이트: 바뀐 것·안 바뀐 것 모두 담은 새 ZIP, **버전 번호는 이전보다 커야 함**, 「Submit for Review」 → 같은 심사 → 게시. 게시를 미뤄 두면 30일 안에 게시해야 함.
  선택: 「Verified CRX Uploads」를 켜면 이후 업데이트를 내 RSA 키로 서명한 CRX로만 올려야 한다(키 잃으면 지원팀, 최대 1주).
  https://developer.chrome.com/docs/webstore/update

---

## 2. Microsoft Edge 추가 기능 (Partner Center)

### a) 개발자 계정 등록
https://learn.microsoft.com/en-us/microsoft-edge/extensions/publish/create-dev-account
- 곳: Partner Center https://partner.microsoft.com/dashboard/microsoftedge/public/login
- 비용: 「There is no registration fee」 — **무료.**
- 필요한 것: **Microsoft 계정(MSA)**(Outlook.com 등). GitHub 계정으로 로그인하면 MSA를 만들어 준다. 회사·학교 계정으로는 등록 불가.
- 계정 유형 **Individual(개인)**: 「게시자 표시 이름이 사용 가능한지」 확인하는 정도로 확인 절차가 짧다. 회사 계정은 며칠~몇 주, 서류·전화 확인.
  개인→회사 전환은 지원하지 않고 반대도 바꿀 수 없다. 국가/지역은 등록 뒤 바꿀 수 없다.
- 게시자 표시 이름: 최대 50자, 사용 권리가 있어야 함. 연락처 입력 → 확인 메일. App Developer Agreement 동의.
- 확인 상태는 Account settings에서 본다. 기다리는 동안 제출 준비는 할 수 있다. 개인 계정의 정확한 확인 시간은 문서에 없음.
- 공개 웹사이트 소유 확인 요구는 문서에서 못 찾음(웹사이트 URL은 선택 항목).

### b) 올리는 파일과 manifest
https://learn.microsoft.com/en-us/microsoft-edge/extensions/publish/publish-extension
- 확장 폴더를 **ZIP**으로 올리면 스토어가 CRX로 바꾼다. 크기 제한은 공식 문서에서 찾지 못했다.
- 2022-07부터 새 확장은 **MV3만** 받는다. https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/manifest-v3
- manifest의 `name`과 `description`이 등록 정보의 이름·짧은 설명이 되며 Partner Center에서는 못 고친다(ZIP을 다시 올려야 함).
- 크롬 확장 옮길 때: `update_url` 빼기, 이름·설명에 「Chrome」이 있으면 「Microsoft Edge」로 바꾸기(인증 통과에 필요).
  https://learn.microsoft.com/en-us/microsoft-edge/extensions/developer-guide/port-chrome-extension
- 다국어 등록 정보를 자동으로 잡게 하려면 manifest에 `__MSG_extensionName__` 같은 i18n 자리표시와 `default_locale`을 쓴다.
- WASM: 엣지 문서에서 `'wasm-unsafe-eval'`을 직접 언급한 문구는 찾지 못했다. 엣지는 크롬 API·manifest 키와 「code-compatible」하다고 적혀 있고,
  CSP 정책(1.2.1)은 원격 스크립트를 내려받아 실행하는 것을 문제 삼는다. 확장 안의 WASM은 같은 Chromium 규칙으로 돌 것으로 보이나 **엣지 문서로는 확인 못 함.**

### c) 등록 정보 그림·글 (언어마다)
- 확장 이름: 적어도 한 언어에 필수(manifest에서).
- **설명: 언어마다 필수, 250~10,000자.** 「Generate with AI」 단추로 초안 생성 가능(시간당 10회).
- **확장 로고: 언어마다 필수**, 1:1, 권장 300×300, 최소 128×128.
- 작은 홍보 타일 440×280(선택), 큰 홍보 타일 1400×560 PNG(선택).
- 스크린샷: **선택**, 최대 6장, 640×480 또는 1280×800.
- YouTube 영상 URL(선택, 광고 끄기).
- 검색어: 선택, 최대 7개, 한 개 30자, 합쳐 21단어.
- 언어: 「Add a language」로 언어를 추가한다. 한국어 선택 가능 여부는 문서에 목록이 없어 **화면에서 확인 필요**(정책 1.7은 선언한 언어마다 설명을 현지화하라고 함).
- Properties: 카테고리(필수), 웹사이트·지원 연락처(선택), 성인 콘텐츠 체크.

### d) 개인정보
- Privacy 페이지: ① Single Purpose ② 권한 사유 ③ 원격 코드 여부(MV3는 불가 → 「No」) ④ 수집 데이터 종류와 준수 인증 체크 ⑤ Privacy Policy URL.
- 개인정보처리방침: 문서는 「확장이 개인정보를 모으면」 필수라고 적는다. 방침은 엣지를 기준으로 쓰고 다른 브라우저 위주로 쓰지 말라고 한다(정책 1.5.2).
  → 크롬용 방침을 그대로 쓰면 「Chrome」만 언급하지 않도록 브라우저 일반 표현으로 고칠 것.
  https://learn.microsoft.com/en-us/legal/microsoft-edge/extensions/developer-policies

### e) 심사
- 인증은 제출 뒤 **최대 영업일 7일.** 통과하면 상태가 「In the Store」.
- 인증 메모(Notes for certification)에 테스트 방법을 적는다. 예: 로컬 시험용 `.numbers` 파일을 여는 방법, 계정 불필요.
- 관련 정책(위 developer-policies 링크)
  - 1.1.2: 「must not reference other browsers」 — 이름·설명·스크린샷에 크롬 등 다른 브라우저를 언급하지 말 것.
  - 1.1.2: 다른 확장과 비슷한 이름·아이콘 금지, 허락 없이 회사를 대표한다고 주장 금지.
  - 2.2: 내용은 직접 만들었거나 허락받은 것이어야 하고, 아니면 「a disclaimer should be added」.
  - 1.1.4: 검색어 7개 이하, 관련 있어야 함.
  - 1.1.3: 완전히 동작해야 함(깨진 링크 없이). 1.1.7: 난독화 금지.
  - 1.1.1: 단일 목적.

### g) ID와 업데이트
- 엣지 스토어는 자체 카탈로그 ID를 쓴다(크롬 이식 문서에 `chrome-extension://[Microsoft-Catalog-extensionID]`라고 적혀 있음). 즉 **크롬 ID와 다르다.**
  이 확장은 다른 확장·사이트와 메시지를 주고받지 않으므로 ID가 달라도 문제없다. 크롬의 `key`를 엣지 ZIP에 남겨도 되는지는 문서에서 확인 못 함 → 엣지용 ZIP에서는 `key`와 `update_url`을 빼는 편이 안전.
- 업데이트: Partner Center에서 확장 선택 → 새 ZIP(버전 올림)이나 메타데이터 변경 → Publish → 인증 최대 영업일 7일. REST API로 자동화 가능.
  업데이트는 Partner Center로만 해야 함(정책 1.2.4).
  https://learn.microsoft.com/en-us/microsoft-edge/extensions/update/update-extension

---

## 3. 네이버 웨일 스토어

출처: 웨일 개발자센터 「배포하기」 https://developers.whale.naver.com/distribution ,
「심사 가이드」 https://developers.whale.naver.com/review_guides (2026-12-01, 사용자 브라우저로 직접 읽음).
처음 조사 도구로는 이 사이트가 막혀서 지휘자가 따로 확인했다.

| 질문 | 결과 |
|---|---|
| a) 계정 등록 | 웨일 스토어(https://store.whale.naver.com)에 **네이버 아이디로 로그인** → 계정 정보 › 개발자에서 개발자 등록(처음 한 번). 개발자 페이지는 https://store.whale.naver.com/developers . 비용·본인 확인 절차는 안내에 없음 |
| b) 올리는 파일 | 확장 폴더를 압축한 **ZIP**. 크기 한도·manifest 조건·WASM에 대한 언급은 안내에 없음(웨일은 크로미움 기반이라 크롬 MV3 확장과 같은 규칙일 것으로 보이나 확인 못 함) |
| c) 그림·글 | 아이콘 **128×128 PNG**(필수), 스크린샷 **1~4장, 1280×800 JPG/PNG**(필수, 작아도 올라가지만 흐릴 수 있음), 상세 설명(선택, 평문만), 언어 선택(필수), 분류 선택(필수), 공개 설정(필수: 공개 / 미등록 = 링크로만 / 비공개 = 개발자만) |
| d) 개인정보 | 등록 화면의 별도 양식은 안내에 없음. 심사 가이드 6절: 개인정보를 모으면 명시적 동의, 핵심 기능에 필요한 최소 데이터만, 데이터 수집을 사용 조건으로 삼지 말 것. **성인용 콘텐츠 포함** 체크 항목이 있음(우리는 해당 없음) |
| e) 심사 | 등록 화면에서 「리뷰 요청」(임시 저장 가능, 미리보기 가능). 기간은 안내에 없음. 거절 사유가 될 수 있는 주요 항목: 단순 이미지·텍스트뿐인 확장(2절), 이름·메타데이터·스크린샷이 기능을 정확히 설명하지 않음(3절), 이미 스토어에 있는 확장과 거의 같음(4절), 설명 범위 밖 데이터 읽기·쓰기와 **기능을 바꾸는 코드를 내려받는 것**(5절), **상표·저작권 등 타인의 권리 침해**(7절, 별도 통지 없이 비공개 처리될 수 있음), 확장 자체가 앱 스토어 역할을 하는 것(9절) |
| f) 크롬 ZIP 그대로 | 공식 안내에 웨일 전용 manifest 키 언급은 없음. i18n은 `whale.i18n` API로 설명(크롬의 `chrome.i18n`과 같은 `_locales` 구조). 우리 확장은 크롬 API를 거의 쓰지 않아(도구 막대 클릭 → 탭 열기) 같은 ZIP으로 시도해 볼 수 있음 — 실제 업로드에서 확인 필요 |
| f) 웨일에서 크롬 웹 스토어 설치 | 공식 확인 못 함. 비공식 블로그들은 웨일 확장 메뉴의 「호환 스토어」로 크롬 웹 스토어 확장을 설치할 수 있다고 함. 그래도 한국 사용자에게 보이려면 웨일 스토어 등록이 낫다(사용자 결정: 세 곳 모두 등록) |
| g) 업데이트 | 개발자센터에 「업데이트」 안내 문서가 따로 있음(이번에 읽지 않음) |

참고한 비공식 자료(공식 아님):
- https://10wontips.blogspot.com/2017/07/naver-whale-browser-gets-extensions.html (2017)
- https://velog.io/@budlebee/%ED%81%AC%EB%A1%AC%EC%9B%A8%EC%9D%BC-%ED%99%95%EC%9E%A5%ED%94%84%EB%A1%9C%EA%B7%B8%EB%9E%A8-%EC%B6%9C%EC%8B%9C%ED%95%98%EA%B8%B0
- https://extrememanual.net/44867 , https://funissu.com/whale-browser-chrome-extension-install (크롬 확장 설치 방법)
- https://github.com/naver/whale-browser-developers
---

## 같은 ZIP을 세 곳에 쓸 때 주의
- 크롬용 ZIP: `content_security_policy.extension_pages`에 `'wasm-unsafe-eval'`을 명시. 원격 코드 없음.
- 엣지용 ZIP: 크롬용에서 `update_url`(있다면)과 `key`를 빼고, 이름·설명·스크린샷·개인정보처리방침에 「Chrome」이 들어가지 않게.
  가장 쉬운 방법은 처음부터 이름·설명에 브라우저 이름을 넣지 않는 것(세 스토어 공통으로 쓸 수 있음).
- 상표: 이름에는 다른 회사 제품명을 넣지 않는다. 설명에는 「.numbers 파일을 엽니다」처럼 파일 확장자를 기능 설명으로 쓰고,
  「○○는 해당 회사의 상표이며 이 확장은 그 회사와 관련이 없다」는 고지를 단다. 같은 단어를 5번 넘게 반복하지 않는다(크롬 키워드 남용 기준).

## 사용자가 직접 해야 할 일

- [ ] **크롬**: Google 계정에 **2단계 인증** 켜기
- [ ] **크롬**: 개발자 대시보드에서 계정 등록, 개발자 계약 동의, **등록비(US$5) 결제**(결제 화면의 금액 확인)
- [ ] **크롬**: 연락 이메일 인증(메일의 링크 누르기). 개발자 이메일은 나중에 못 바꾸므로 신중히 고르기
- [ ] **크롬**: 거래자/비거래자 자기 신고(판단은 본인 책임. 거래자로 신고하면 이름·전화·주소가 공개됨)
- [ ] **크롬**: 게시자 이름 정하기. (선택) 공식 사이트 표시를 원하면 Search Console로 사이트 소유 확인
- [ ] **엣지**: Microsoft 계정(MSA) 준비 또는 GitHub로 로그인 → Partner Center에서 Edge 프로그램 등록(**Individual** 선택 — 뒤에 못 바꿈), 국가 「대한민국」(뒤에 못 바꿈), 게시자 표시 이름(50자 이하), 연락처, 계약 동의
- [ ] **엣지**: 확인 메일 받기, Account settings에서 확인 상태 보기
- [ ] **웨일**: 웨일 스토어에 네이버 아이디로 로그인 → 계정 정보 › 개발자에서 개발자 등록(처음 한 번)
- [ ] **웨일**: 등록 화면에서 언어·분류·공개 설정을 고르고 「리뷰 요청」(제출 확인은 본인이)
- [ ] 각 스토어 개인정보 양식의 「인증」 체크와 최종 제출 단추(동의·제출은 본인이)
- [ ] 거부·문의 메일 확인(심사 결과는 등록한 이메일로 옴)

## 확인하지 못한 것

1. 웨일: 등록비·본인 확인 절차, 패키지 크기 한도, manifest·WASM 조건, 심사 기간, 업데이트 방법(공식 안내 두 쪽에 없음)
2. 웨일에서 크롬 웹 스토어 설치가 공식 지원인지(비공식 블로그로만 봄)
3. 크롬 등록비 금액이 등록 안내 페이지 본문에는 없음(2026-04-28 공식 블로그의 「$5」로 확인). 결제 화면에서 다시 볼 것
4. 크롬 상세 설명의 글자 수 한도(문서에 없음)
5. 크롬에서 데이터를 전혀 안 다루는 확장도 개인정보처리방침 URL이 필수인지(정책 문구는 「사용자 데이터를 다루면」 필수)
6. 크롬 계정 등록·거래자 신고 처리에 걸리는 시간
7. 엣지 패키지 크기 제한, 엣지 문서의 `'wasm-unsafe-eval'` 직접 언급, 크롬 `key`를 엣지 ZIP에 남겨도 되는지
8. 엣지 등록 정보 언어 목록에 한국어가 있는지(화면에서 확인 필요), 개인 계정 확인에 걸리는 시간
