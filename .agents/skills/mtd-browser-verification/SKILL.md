---
name: mtd-browser-verification
description: mytradingdesk의 지정 UI 흐름을 기존 Playwright E2E로 재현하거나 캡처할 때 사용한다. 운영 화면을 무조건 열거나 새 브라우저 테스트 체계를 설치하지 않는다.
metadata:
  version: "1.0.0"
  author: mytradingdesk
---

# 기존 E2E 기반 브라우저 검증

[공통 규칙](../../../PROJECT_RULES.md)의 실계좌 보호·검수 공간을 따른다. 구현자·정식 검수자(Reviewer) 또는 실제 브라우저 실행 환경이 있는 Gemini가 지정 범위에서 사용한다.

## 실행 환경 선택

먼저 후보 소스의 [E2E 패키지](../../../tests/e2e/package.json), [기본 설정](../../../tests/e2e/playwright.config.ts), [격리 후보 설정](../../../tests/e2e/playwright.n13.config.ts), [소스 확인](../../../tests/e2e/support/n13-source-proof.mjs), [서버](../../../tests/e2e/support/n13-server.mjs), 해당 spec·mock을 읽는다.
기존에 설치된 runner·브라우저를 사용한다. 누락되면 실행 불가와 필요한 준비를 보고한다. 자동 `npx --yes` 다운로드·전역 설치·새 설정 파일 생성을 하지 않는다. 기존 테스트를 다른 CLI로 옮기지 않는다.

N13 후보 환경은 선택한 소스를 빌드해 같은-origin 로컬 서버에서 검증한다. 발행자가 지정한 `N13_SOURCE_PHASE`(staged/commit), `N13_EXPECTED_HEAD`, `N13_EXPECTED_TREE`와 실제 후보를 대조한다. 미커밋 파일이 staging에서 빠져 있으면 그 파일까지 검사됐다고 쓰지 않는다. expected 값을 현재 소스로 자동 치환해 불일치를 승인하지 않는다.
`N13_ARTIFACT_DIR`는 지정 임시 공간, `WEB_GATEWAY_URL`은 지시서의 격리 주소를 쓴다. 운영 8080/2997을 후보 서버로 재사용하지 않는다. worker와 server의 소스 식별이 같고 service worker가 차단됐는지 확인한다. N13이 지원하지 않는 경로는 mock 계약을 확인해 범위를 한정하거나 다른 승인된 격리 환경을 사용한다.

## 선택·실행

필요한 환경변수가 준비된 검증 공간의 `tests/e2e`에서 기존 runner를 호출한다. 아래는 고정된 하나의 spec/프로젝트를 선정했을 때의 형태다.

```bash
npm run test -- --config=playwright.n13.config.ts "$E2E_SPEC" --project="$E2E_PROJECT" --list
npm run test -- --config=playwright.n13.config.ts "$E2E_SPEC" --project="$E2E_PROJECT"
```

실제 프로젝트 ID는 기본 설정의 desktop-chromium/mobile-chromium이다. `--list`는 선택 확인이며 실행 성공이 아니다. 선택 건수·skip·실패를 구분한다. 의도한 mock·발신 차단이 없는 경로에서 제출/정정/취소를 누르지 않는다.
새 수동 흐름은 사용 가능한 브라우저 도구의 현재 DOM/화면을 확인하고 상호작용 뒤 상태를 다시 읽는다. 외부 패키지나 브로커 접속을 자동으로 추가하지 않는다.

## 증거

소스 식별·실행 명령·선정/실행 건수·상태·캡처/trace 위치를 작업 기록에 남긴다. 캡처는 필요한 화면을 실제로 열람하고 시장·세션·크기·조작 상태와 연결한다. 자동 실행·캡처 생성·시각 열람은 각각 별도 결과다. 운영 계좌·인증값이 캡처에 들어가지 않도록 합성 입력을 쓴다.
