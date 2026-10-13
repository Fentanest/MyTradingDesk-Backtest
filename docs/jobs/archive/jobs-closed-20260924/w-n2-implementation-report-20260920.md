# W-N2 구현 보고 — 워치봇 폼 세션 필수 조건 정합화 · 2026-09-20

## 대상과 기준

- 기준 소스: `main` `01b678f76ae0df6e2fd2ade7ed2d49fd083bd841`.
- 착수 상태: 접근 가능한 추적·비추적 작업트리 변경 0건. Git 상태 조회 중 운영 데이터 디렉터리 권한 경고가 있었으나 해당 디렉터리는 읽거나 수정하지 않았다.
- 구현 범위: `w-n2-execution-20260920.md` 항목 1~4. 서버 검증, 세션 어휘, payload 형식, legacy migration은 변경하지 않았다.
- 최종 E2E 후보: staged tree `d2a8010ba268f8cb23d1b233603c5ad8fd8df4cb`(HEAD와 일치 확인).

## 변경 내용

1. `runtime-events.ts`의 세션 필수·시장 어휘 검사를 트리거 종류와 무관하게 적용했다. 빈 값은 서버 422와 같은 `market_session이 없어 실행할 수 없습니다...` 문구로, 시장 불일치는 기존 허용 어휘(`watchBotSessionOptions`)로 차단한다.
2. 폼의 세션 라벨을 항상 `대상 세션 (필수)`로 표시하고, `validateWatchBotJobForm`에 시장·세션 입력을 추가해 생성·수정·저장 후 시작 모두 저장 요청 전에 차단한다.
3. 빈 값 또는 지원하지 않는 세션을 가진 legacy 잡은 워크스페이스 행과 상세 화면에 수정 요구 안내를 표시한다. 시작·즉시 실행 버튼은 비활성화하고, 설정 저장도 폼 검증에서 차단한다. 유효한 `J/NX/UN/daytime/premarket/regular/after`는 유지한다.
4. Python 실행 표면 계약을 현행 `is_new_entry_window_open_at_minutes` 호출로 갱신했다. 코드 대조 결과 선택 세션의 `session_context.local_minutes()`로 진입 창을 계산하고, 가드는 `desired_order_for_signal`보다 먼저 계산되며 최종 차단은 `Side::Buy`에만 적용된다. 강제·보호·장기 청산 분기는 그보다 먼저 처리되므로 신규 진입만 막고 청산은 계속되는 의미가 보존됐다. `is_force_exit_due_at_minutes`도 같은 선택 세션 분을 소비함을 계약에 고정했다.
5. 격리 Playwright spec을 추가해 생성(빈 세션 저장 0건), 수정(미상 세션 저장 0건), 시작/즉시 실행 비활성화를 desktop/mobile에서 함께 검증했다.

## 검증 결과

| 검사·명령·범위 | 선택 수 | exit | 결과·증거 |
|---|---:|---:|---|
| `node --import tsx ../../../../docs/jobs/todo/three-week-review-20260920/n2-ui-repro.mjs` (`strategy_builder/frontend`) | 빈 세션 반례 3종(`bar_close`, `session_open`, `session_close`) + 관찰용 `quote_tick` 1종 | 0 | 반례 3종 모두 차단 사유 1개 이상. `quote_tick`도 기존 dry-run 사유와 세션 사유를 함께 유지. 콘솔 출력 |
| `node --import tsx --test src/lib/watch-bot/runtime-events.test.ts src/components/board/watch-bot/useWatchBotJobFormState.test.ts` | 파일 2개, 테스트 28/28 | 0 | PASS. 반례 3종, `quote_tick` 빈 세션 유지, 유효 `UN` 통과, legacy 빈/미상/유효 분류 포함 |
| `.venv-tests/bin/python -m pytest ...::test_document_time_window_guard_execution_surface -q` | 파일 1개, 테스트 1/1 | 0 | PASS. 현행 함수명·선택 세션 컨텍스트·가드 선행·BUY 한정 차단 계약 |
| `./node_modules/.bin/tsc --noEmit` | TypeScript 프로젝트 1개, compiler 파일 858개 | 0 | 오류 0 |
| `eslint` 명시 파일 목록 | W-N2 변경 프런트 파일 7개 | 0 | 오류 0, 경고 0 |
| Playwright `--list`, `w-n2-session-required.spec.ts` | spec 1개, 프로젝트별 1건씩 총 2건 | 0 | desktop-chromium + mobile-chromium 선택 확인 |
| Playwright 실제 실행, 같은 spec | 2/2 | 0 | desktop 1440×1100, mobile 390×844에서 생성·수정·시작 흐름 실제 조작 PASS. 외부/브로커/주문 전송 0 |
| desktop/mobile 캡처 실제 열람 | 캡처 2개 | 0 | desktop: 안내와 비활성 시작/즉시 실행 확인. mobile: 안내 문구 정상 줄바꿈, 겹침·가로 잘림 없음 |
| `git diff --cached --check` | 커밋 대상 10파일 | 0 | 공백 오류 없음 |

E2E 증거:

- `/tmp/n13-step1-artifacts-w-n2-final/candidate-manifest.json`
- `/tmp/n13-step1-artifacts-w-n2-final/network-counters.json`
- `/tmp/n13-step1-artifacts-w-n2-final/network-tests/`
- `/tmp/n13-step1-artifacts-w-n2-final/screenshots/desktop-chromium-w-n2-session-required.png`
- `/tmp/n13-step1-artifacts-w-n2-final/screenshots/mobile-chromium-w-n2-session-required.png`

중간 실패도 통과로 세지 않았다.

- 수정 전 제공 반례 스크립트는 폐기된 `/tmp/mtd-review-20260920/candidate` 절대 경로와 TS loader 부재로 exit 1이었다. 저장소 현행 소스를 상대 경로로 읽고 기존 `tsx` loader를 쓰도록 실행 증거 스크립트만 정정한 뒤 위 최종 exit 0을 얻었다.
- E2E 1차는 상세 GET의 query string을 fixture가 받지 못해 desktop/mobile 2건 모두 timeout(exit 1). `?*`를 받도록 fixture를 고친 최종 staged 후보에서 2/2 PASS했다.
- 단위 중간 실행은 새 안내 문자열 기대가 실제 `다시 선택` 문구 대신 `수정`을 찾아 27/28, exit 1이었다. 제품 의미를 낮추지 않고 테스트 기대만 실제 안내로 고쳐 최종 28/28 PASS했다.

## 추가 전체 검사와 남은 이슈

- `GOCACHE=/tmp/w-n2-validate-go-cache bash scripts/validate-all.sh --full`: exit 1. 이번 항목 4가 W-R01의 중단 원인을 해소해 저장소 계약 273/273와 후속 Python 305/305는 PASS했다. 다음 `브로커 API 명세 인덱스`가 현 HEAD의 허용목록 밖 기존 파일 4개(`broker-api-changes-20260919-ko.md`, `kiwoom-rest-api-spec.json`, `toss_asyncapi.json`, `한국투자증권_오픈API_전체문서_20260909_030000.xlsx`) 때문에 중단됐다. W-N2 범위 밖이므로 수정하지 않았고 이후 단계는 미실행/미확인이다.
- 추가로 실행한 프런트 전체 `npm run lint`는 W-N2 밖 기존 파일에서 19 errors/6 warnings(25 problems), exit 1이었다. 명시 선택한 W-N2 7파일 ESLint는 오류·경고 0, exit 0이다. 범위 금지 때문에 기존 파일은 수정하지 않았다.
- push·배포는 수행하지 않는다.

## 커밋 상태

- 커밋: `f51c3ff5` (`워치봇 세션 필수 조건을 정합화한다`)
- 원격 반영: 미실행
- 배포: 미실행
