# Microsoft Store 등록 정보 초안

작성: 2026-12-01. 파트너 센터 입력 칸에 붙여 넣을 글과 고를 값을 모았다.
패키지 만드는 법과 규정 조사는 [msix.md](msix.md)에 있다.

## 지킬 것

- 제목과 검색어에는 `leafcanvas`만 쓴다. 다른 회사의 제품 이름은 넣지 않는다.
- 호환 형식은 설명문에서 한 번만 밝히고, 상표·비제휴 고지를 붙인다.
- 화면 사진은 직접 만든 합성 학습지나 권리가 있는 자료로만 찍는다. 출판사 학습지와 다른 회사 앱 화면은 넣지 않는다.
- 안 되는 기능을 숨기지 않는다.

## 기본 값

| 칸 | 값 |
|---|---|
| 제품 이름 | leafcanvas |
| 범주 | 교육 (보조: 생산성) |
| 가격 | 무료 |
| 패키지 | `scripts/Build-Msix.ps1`로 만든 MSIX(스토어가 서명). 버전은 `-Version 1.0.0.0`처럼 첫 자리를 1 이상으로 |
| 제한된 기능 사유(runFullTrust) | [msix.md](msix.md) 2-4절 초안 |
| 개인정보 처리방침 주소 | https://techkwon.github.io/leafcanvas/privacy.html |
| 웹 사이트 | https://techkwon.github.io/leafcanvas/ |
| 지원 연락처 | https://github.com/techkwon/leafcanvas/issues |
| 저작권 표시 | Copyright (c) 2026 techkwon. MIT OR Apache-2.0 |
| 추가 라이선스 조건 | 오픈소스(MIT 또는 Apache-2.0). 소스: https://github.com/techkwon/leafcanvas |

## 한국어 소개

**짧은 설명**

> 학습지를 내 PC에서 바로 열고 고치는 교육용 편집기입니다. 파일은 기기 밖으로 나가지 않습니다.

**설명**

> leafcanvas는 학습지를 내 PC에서 열고 편집하는 독립 오픈소스 교육용 도구입니다.
>
> Apple의 Numbers에서 쓰는 .numbers 파일을 열고, 지원하는 항목을 편집해 .numbers 형식으로 다시 저장할 수 있습니다. Pages의 .pages 파일과 Keynote의 .key 파일은 보기만 지원합니다.
>
> 할 수 있는 일
> • 시트를 넘기며 학습지 보기, 확대·축소·화면 이동
> • 글상자와 도형의 글 고치기, 표의 칸 고치기
> • 객체 옮기기·크기 바꾸기·삭제, 글상자와 그림 추가(문서에 따라)
> • 고친 문서를 새 .numbers 파일로 저장
> • PDF로 내보내기(A4 맞춤 또는 원래 크기)
> • zip으로 묶여 내려온 문서도 그대로 열기
>
> 안심하고 쓰세요
> • 여는 파일은 기기 안에서만 처리합니다. 서버로 보내지 않습니다.
> • 광고, 사용 통계, 추적이 없습니다. 로그인도 없습니다.
>
> 미리 알아 두세요
> • Windows 11에서 바로 실행됩니다. Windows 10에서는 Microsoft Edge WebView2 런타임이 있어야 합니다(대부분의 PC에 이미 있습니다).
> • 비공식·독립 구현입니다. 편집하기 전에 원본 파일을 따로 보관해 주세요.
> • 수식 계산, 차트 편집, 새 펜 그리기는 지원하지 않습니다.
> • .pages와 .key는 보기 전용이며 화면 구성이 원래 앱과 다를 수 있습니다.
> • 문서에 쓰인 글꼴이 PC에 없으면 비슷한 글꼴로 보입니다.
> • HEIF 등 일부 그림은 자리 표시로 나옵니다.
>
> Apple, Numbers, Pages, Keynote는 미국 및 기타 국가에서 등록된 Apple Inc.의 상표입니다. leafcanvas는 독립적으로 개발되었으며 Apple Inc.와 제휴 관계가 없고, Apple Inc.의 후원이나 승인을 받지 않았습니다.

**제품 기능(목록 칸)**

- 학습지를 PC에서 바로 열기
- 글·표 칸 고치기, 객체 옮기기
- 새 파일로 저장, PDF 내보내기
- 파일을 기기 밖으로 보내지 않음
- 광고·추적·로그인 없음
- 오픈소스

**검색어(7개 이하)**

학습지, 워크시트, 교사, 수업 자료, 스프레드시트, 편집기, 뷰어

## 영어 소개

**Short description**

> An educational editor that opens and edits worksheets right on your PC. Your files never leave the device.

**Description**

> leafcanvas is an independent, open-source educational tool for opening and editing worksheets on your own PC.
>
> It opens .numbers files (the format used by Apple's Numbers), lets you edit the supported items and saves them back as .numbers. Pages .pages files and Keynote .key files are view-only.
>
> What you can do
> • Browse sheets, zoom and pan
> • Edit text in text boxes and shapes, edit table cells
> • Move, resize and delete objects; add text boxes and pictures (depending on the document)
> • Save the edited document as a new .numbers file
> • Export to PDF (fit to A4 or original size)
> • Open documents that arrived wrapped in a zip
>
> Private by design
> • Files are processed on your device only. Nothing is uploaded.
> • No ads, no analytics, no tracking, no sign-in.
>
> Good to know
> • Runs out of the box on Windows 11. On Windows 10 it needs the Microsoft Edge WebView2 Runtime (already present on most PCs).
> • This is an unofficial, independent implementation. Keep a copy of your original file before editing.
> • Formula calculation, chart editing and new pen drawing are not supported.
> • .pages and .key are view-only and may look different from the original app.
> • Fonts that are not installed on your PC are shown with similar ones.
> • Some pictures (such as HEIF) appear as placeholders.
>
> Apple, Numbers, Pages and Keynote are trademarks of Apple Inc., registered in the U.S. and other countries. leafcanvas is independently developed and is not affiliated with, sponsored or endorsed by Apple Inc.

**Search terms**

worksheet, teacher, classroom, spreadsheet, editor, viewer, education

## 연령 등급 설문

폭력, 선정성, 도박, 약물, 욕설, 사용자 간 소통, 위치 공유, 구매 기능: 모두 **없음**.
개인정보 수집: **없음**. 인터넷 접속: 앱이 스스로 하는 접속 **없음**.

## 화면 사진

- 최소 1장, 1366×768 이상 PNG. 4장 안팎을 권한다.
- 찍을 장면: ① 시작 화면 ② 학습지를 연 화면 ③ 글을 고치는 화면 ④ 표의 칸을 고치는 화면.
- 저장소의 합성 학습지(`fixtures/synthetic/`)는 시험용이라 모양이 단순하다. 보기 좋은 사진을 원하면 직접 만든 학습지(권리가 본인에게 있는 것)로 찍는다.

## 손으로 해야 하는 일

1. 파트너 센터 개발자 계정을 만들고 본인 확인을 마친다.
2. 앱 이름 `leafcanvas`를 예약한다.
3. 제품 ID 화면에서 패키지 이름, 게시자(`CN=…`), 게시자 표시 이름을 확인해 알려 준다(패키지를 그 값으로 다시 만든다).
4. 패키지를 올리고, 위 소개문·검색어·화면 사진을 넣는다.
5. 연령 등급 설문에 답하고, 개인정보 처리방침 주소를 넣는다.
6. 제출한다. 인증 결과는 메일로 온다.
