# MyTradingDesk 변경 영역별 검증 안내

범위·단계·재사용·종료 정책은 PROJECT_RULES.md가 정본이다. 이 문서는 기존 도구 안내이며 전 행을 매번 실행하는 목록이 아니다. 명령은 저장소 루트 기준이며 고정된 후보를 포함하는 허용 공간에서 실행한다.

캔들 저장소 시험 환경: `bash scripts/prepare-test-environment.sh`로 worktree 로컬 `.venv-tests`에 현재 `backtester[dev]`를 editable 설치한다(재실행 시 환경·pip 캐시 재사용); 이후 `bash scripts/verify-repository-contracts.sh`는 기존 기본 경로를 사용한다.

| 변경 영역 | 우선 읽을 진입점·검사 |
|---|---|
| Go gateway·coordinator | 해당 go.mod·관련 _test.go, 실제 패키지 go test와 지원하는 -run; 증거 기록에는 가능하면 -json |
| Rust engine·봉·원장 | `apps/open-trading-api/core-engine-rust/Cargo.toml`·모듈 헤더·관련 테스트, 실제 필터의 cargo test; 0건 확인 |
| 시간대·거래일 | `scripts/tz-matrix-test.sh`의 run_suite·FAST/SLOW, 예 `gateway --strict`; 실제 관련 스위트 |
| 백테스터 | `apps/open-trading-api/backtester/tests`, 기존 `.venv-tests/bin/python -m pytest`와 선정 파일 |
| 프론트 상태·API·지표 | 현재 package.json·인접 .test.ts·frontend-shared·backtester frontend tsconfig 및 동기화 소비자 |
| 브라우저·UI | `tests/e2e/package.json`, playwright.config.ts·playwright.n13.config.ts·관련 spec/support, mtd-browser-verification의 격리 절차 |
| 저장소 금지·언어 간 계약 | `scripts/verify-repository-contracts.sh`, `tests/architecture`, repo-wide 최소 허용목록 |
| Python 경고 기준선(clippy·Ruff F/B·Ruff UP/I) | `scripts/check-validation-warning-baseline.py`와 `scripts/validation-warning-baseline.json`. Ruff UP/I 는 현재 `apps/open-trading-api` 영역을 (파일·규칙·코드 문맥 해시) 단위로 동결해 baseline 에 없는 새 위반만 실패(exit 1), 사라진 항목은 stale 보고(실패 아님). 검사는 `validate-all.sh --baseline/--full` 의 「Ruff UP/I violation baseline」 단계, 재생성은 같은 영역에서 `.venv-tests/bin/python -m ruff check . --select UP,I --output-format=json` 결과를 `--tool ruff-upi --package <영역> --write-baseline` 으로. 기준선 재생성은 새 위반을 지우는 것이므로 승인된 정리 작업에서만. 검사기 단위 테스트는 `tests/architecture/validation_suite_contracts.py` |
| 생성기·공용 미러 | `docs/generated-code-policy.md`, `scripts/check-generated-drift.py`, `apps/open-trading-api/scripts/sync-frontend-shared.mjs` |
| 주문 전송 경계 | 후보에 있는 `scripts/check-n18-order-boundaries.py` 헤더·선택 범위, 조회 허용·주문 신호 0 부정 단언. 실주문 금지 |
| 캔들 형식·결손·원장 | `tests/architecture/candle_integrity_scanner.py`, Rust/Go 계약, `scripts/scan-candle-integrity.py`; 작업 중 합성·관련 좌표, 최종 전수는 정본 전체 검사 |
| NXT writer·reader·cutover | `scripts/tests/test_nxt_calendar.py`와 Rust/Go 소비자, 실제 운영 게이트는 배포 런북 |
| 문서·스킬·운영 보조 코드 | 링크·참조·메타데이터·복사본·의미 충돌·`python3 -m unittest discover -s tests/agent_ops -v` |

검사 파일이 작업트리에만 있고 최종 후보에는 없으면 최종 후보 증거로 사용하지 않는다. 실제 옵션·버전·필터를 후보에서 확인한다. 필터가 없으면 기존 관련 검사·최소 대체와 필수 기준의 차이를 기록한다. 낡은 CLI 옵션을 추정하지 않는다.

## BT-DEGATE 문서·공동 계약 확인

공동 전략 문안과 manifest는 두 저장소의 같은 바이트를 확인하고 `tests/architecture/strategy_manifest_contracts.py`로 파일 목록·해시를 검사한다. `scripts/sync-strategy-schema.py --check`는 전략 schema와 US 세션 계약의 생성 사본을 검사하며 semantics/manifest 생성기가 아니다. 달력 원장·row-proof가 없다는 이유로 정상 봉 실행을 거절하는 옛 기대값은 현행 인수 근거로 사용하지 않는다. 실제 수치 손상·자료 없음·실패와 미실행은 구분한다. W4 표시·I1/I2 격리 인수는 별도 후속이며 문서 검사 통과를 대신 사용할 수 없다.

## BT-UNCOVER 최종 후보 필수 검사

BT-UNCOVER 후보는 `bash scripts/verify-bt-uncover-final.sh`를 필수로 실행한다. 이 진입점은 기본 Python 패키지 전체(기간 라벨·helper 순서·구독 속성·첫 준비 봉 교차 회귀 포함)와 `RUN_REAL_LEAN_DEFAULTS=1`의 실제 LEAN 수치 probe를 함께 실행한다. 두 단계의 JUnit에서 양수 선택·실패0·skip0과 실제 LEAN 수치 산출물 존재를 확인하며 `/tmp/bt-uncover-final.*`에 남긴다. probe는 설치된 이미지와 합성 자료만 사용하고 네트워크는 차단한다. 이미지를 자동으로 받거나 공용 서비스를 시작하지 않는다.

기본 Python은 worktree의 `.venv-tests/bin/python`이며 다른 검수 환경에서는 `BT_UNCOVER_TEST_PYTHON`으로 지정한다. 실행 로그·입력 해시와 최종 후보 SHA에 두 단계 결과를 연결해 제출한다. 아래 최종 통합 검사도 해당 단계에서 수행한다.

## 최종 통합 후보 검증·통합 대상 반영 전

```bash
bash scripts/validate-all.sh --full
```

캔들 구성에서는 N17 Redis writer-authority 게이트와 관련 스크립트가 제거됐다. 현재 validate-all.sh에 실제 포함된 단계만 실행 대상으로 삼는다. 문서 정합은 저장소 계약의 아키텍처 검사와 환경 예시 계약을 사용한다. 별도 doc_sync 검사기는 현재 추적 소스에서 발견되지 않았다.

내부 strict 전체 시간대 검사를 포함해 결과를 기록하고 별도 `all --strict`를 중복하지 않는다. 이후 변경·입력·환경으로 무효화된 검사만 재실행한다. 스크립트가 실행하지 않는 브라우저 동작·운영 배포 게이트는 별도 선정한다. E2E `--list`는 발견/선택 확인이지 브라우저 테스트가 아니다.

이것은 보존용 커밋마다 실행하는 목록이 아니다. 중간 묶음 검수에는 관련 증거·필요한 재현을 사용하고 최종 후보에서 남은 필수 검사를 회수한다. 기존 CI·브랜치 보호·배포 필수 검사를 우회하지 않는다.

## 증거 기록

기존 작업 기록에 검사·명령·옵션·범위 / 새 실행·재사용·이월·대상 아님 / 대상 소스·입력·환경 / 결과·종료·증거 위치를 남긴다. 수동 시각 검수는 선정·실제 열람·관찰·캡처를 구분한다. 실행 중 소스나 운영 입력이 바뀌면 혼합 결과로 표시한다. 비밀값·계좌 식별값은 기록하지 않는다.

`agent_ops.py run-test`가 알 수 없는 사용자 정의 출력 형식의 양수 테스트 건수를 해석하지 못하면 미확인으로 남긴다. `--kind static`으로 바꿔 테스트 선택 확인을 우회하지 말고 실제 로그 형식에 맞는 파서를 추가하거나 기존 검사 증거를 정식 검수에 제공한다.
