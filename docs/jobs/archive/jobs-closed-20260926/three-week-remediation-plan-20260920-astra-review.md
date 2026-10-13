# Astra 기술 검토 지시 — three-week-remediation-plan-20260920 v1

- 역할: Codex **Astra**(`gpt-6-astra`), 계획의 기술 검토·반박. 총괄·감사·최종 판정은 Claude. **읽기 전용** — 제품 코드·테스트·설정·문서를 수정하지 말고 테스트·빌드도 실행하지 마라(정적 확인만). git은 읽기 전용.
- 저장소: /home/better0101/projects/mytradingdesk, HEAD `d2a94b20`(main). 통합 커밋 `ff51c969` 이후 제품 코드 변경 0.
- 먼저 `PROJECT_RULES.md`(「반박 라운드와 종결」·「증거 없는 반박은 무게 0」)와 `AGENTS.md`「계획 검토 — Astra」를 읽는다.
- 검토 대상 정본: `docs/jobs/todo/three-week-remediation-plan-20260920.md`(v1, 이 파일 옆). 계획의 근거 원문: `docs/code-work-review-20260920.md`, `docs/reviews/three-week-review-20260920.md`와 그 증거 폴더, `docs/reviews/review-closed-20260920/`, `docs/jobs/archive/main-consolidation-20260920/INTEGRATION-RESULT.md`·`validate-all-full.log`, 오프라인 정본(`docs/jobs/todo/n14-calendar-liveness-ingest-plan-20260907.md`, `n2-session-engine-plan-20260904.md`, `n13-desk-portfolio-ui-and-n7f-followups-20260907.md`, `n16-intraday-minute-cache-plan-20260909.md`, `n17-todaybar-authority-phase-b-20260909.md`, `n7s9-ingest-observability-contract-20260909.md`, `n15-us-session-candles-plan-20260908.md`, `n18-krx-aftermarket-20260909.md`, `n10-bar-selection-plan-20260905.md`, `m2-series-ledger-incremental-store-20260909.md`, `n1-data-integrity-ingest-plan-20260904.md`, `n4-etf-tax-expansion-20260909.md`, 관련 `docs/jobs/archive/*-rebuttal-*/r*.md`). 계획 §3에 적힌 파일:행은 직접 열어 대조하라. 입력 사본이 아니라 저장소 전체를 볼 수 있으므로 "파일이 없다"는 판단은 `rg --files --hidden --no-ignore`로 확인한 뒤에만 하라.

## 집중 검토 항목

요구사항 누락, 범위/시점 혼동, 원문 오독, 잘못된 보류, 중복 재구현, 소비자 미연결, 순환 의존, 공유 소유권 충돌, 검증 불가능한 완료 조건, 안전하지 않은 권위 승격/rollback. 특히:
1. §3.1 T-R01-4: 새 LS 명세를 원본으로 채택하고 fixture 계보를 재검증하는 방향이 N4 §2-C·r1 §5.1과 충돌하지 않는가. t1901 예시 동일성 판정 확인.
2. §3.1 T-N1-a: `DurableReplace` 경로에서 cap 검사가 발행보다 선행하는지(`data_integrity_ledger.rs:2034`, `:2815-2823`) 정적으로 확인하고, 제안한 단위 테스트가 last-good 계약을 실제로 고정하는지.
3. §3.2 T-I: 정본 §3-1에 이미 정의된 조항과 "source 우선순위" 외에 미정인 조항이 더 있는지(예: 세대 식별자 조합, `holding_snapshot` 원천). D1을 표시 활성화에만 묶은 분리가 타당한지.
4. §4 W-D: 공유 계약(창 필드)을 optional 도입 후 필수화하는 순서가 "capability 인수 전 큐 비활성" 조항과 정합한지. LS coordinator 최종 경계(N18 §3-2) 보존.
5. §4 W-G vs W-IJ 파일 소유(`pricing/store.go` vs `pricing.go`/`resolver.go`) 충돌 여부. `refresh.go` 번들 교체가 N13 TWR 경로에 미치는 영향.
6. §4 W-F2: "schema3"의 코드 대응(원장 `schema_version 3` + `candle_slot_contract_sha256`)이 N13 §7.13의 뜻과 같은지. rollback 경로 존재 여부.
7. §4 W-N17R: 격리 Redis 없이도 순수 함수로 고정할 수 있는 계약과 실제 Redis가 필요한 계약의 경계가 맞는지. 게이트에서 SKIP을 실패로 표시하는 방식이 CI 강제 검사 비활성화 금지와 충돌하지 않는지.
8. §4 W-A1: N16 §5 CAS 문구 조정과 N17 공유 파일 SHA 동결의 선후, N16에 allocator/fence를 만들지 않는 조건 유지.
9. §4 W-N7S9: 실행 계약 원문 부재 상태에서 1단계(복원/재작성)를 문서 작업으로 둔 것이 타당한지. 통합 보관(`docs/jobs/archive/main-consolidation-20260920/m2_chain-20260919/`)에 원문이 있는지 확인.
10. §5 DAG: 순환 의존·소유자 없는 연결이 남았는지. `main.rs` 순서(W-F1→W-D→W-A1)의 현실성.
11. §6: 재사용으로 표시한 결과의 근거(대상 diff 0)가 맞는지. `tz-matrix-test.sh gateway/engine --strict`가 `validate-all --full`의 `all --strict`에 포괄되는지 실제 스크립트로 확인.
12. §8 보류 항목 중 실제로는 결정 없이 진행 가능한 것, 반대로 계획이 임의로 정한 제품 의미(가격·세션·거래 허용·데이터 처분)가 있는지.

## 출력

`docs/jobs/todo/three-week-remediation-plan-20260920-astra-review.md`는 수정하지 말고, 결과를 **표준 출력(최종 메시지)**에만 적어라. 형식: 항목마다 「차단 / 비차단 / 권고 / 미확인」 + 근거(파일:행·원문 짧은 인용) + 계획의 어느 절을 어떻게 바꿔야 하는지. 함수 이름·형식·취향은 차단으로 올리지 마라. 실행하지 않은 검사를 실행했다고 쓰지 마라. 서명 Astra.
